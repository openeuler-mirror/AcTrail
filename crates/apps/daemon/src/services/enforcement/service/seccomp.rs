//! Applies file mutation policy to seccomp tasks using their owning process identity.

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use config_core::daemon::{EnforcementDecision, EnforcementSeccompSyscall};
use control_contract::reply::ControlError;
use linux_platform::file_seccomp::KernelFileSeccompSyscall;
use model_core::ids::TraceId;
use model_core::process::ProcessIdentity;
use plugin_system::{ControlDecisionBudget, ControlVerdict, DecisionScope, FilePolicyOperation};
use process_identity::{ProcessIdentityLookup, ProcessIdentityReader, TaskLookupError};
use trace_runtime::registry::TraceRuntime;

use super::FileBackend;
use super::audit::{
    Decision, DecisionSource, EnforcementOutcomeDraft, SyncPluginFallbackReason, outcome_draft,
};
use super::decision::{control_decision_request, release_in_flight, reserve_in_flight};
use super::worker::{CachedDecision, ReusableDecisionKey};
use crate::services::control_runtime::ControlPluginRuntime;
use crate::services::identity::TraceIdentityResolver;
use crate::services::seccomp_notify::{
    NotificationContinuation, TraceePath, read_c_string, target_exited,
};
use access_control::policy::file::{EnforcementRule, RuleDecision};

impl FileBackend {
    pub(super) fn handle_seccomp_notification(
        &mut self,
        trace_runtime: &TraceRuntime,
        processes: &dyn ProcessIdentityLookup,
        identity_reader: &dyn ProcessIdentityReader,
        control_plugins: &ControlPluginRuntime,
        notification: &libc::seccomp_notif,
        continuation: &mut NotificationContinuation,
    ) -> Result<Option<EnforcementOutcomeDraft>, ControlError> {
        let Some(request) =
            MutationRequest::from_notification(notification, &self.seccomp_syscalls)
        else {
            return Ok(None);
        };
        if self.default_decision == EnforcementDecision::Allow
            && !self.rules.has_operation_rules(request.operation)
        {
            return Ok(None);
        }
        let path = match request.absolute_path(self.seccomp_path_max_bytes) {
            Ok(Some(path)) => path,
            Ok(None) => return Ok(None),
            Err(error) => {
                continuation.deny_errno(libc::EACCES)?;
                tracing::warn!(
                    error.code = %error.code,
                    error.message = %error.message,
                    "file mutation denied because its target path could not be resolved"
                );
                return Ok(None);
            }
        };
        let Some((trace_id, process)) =
            traced_process(trace_runtime, processes, identity_reader, notification.pid)?
        else {
            return Ok(None);
        };
        let capability = match request.operation {
            FilePolicyOperation::Mkdir => {
                model_core::capability::Capability::EnforcementFileMkdirSeccomp
            }
            FilePolicyOperation::Rmdir => {
                model_core::capability::Capability::EnforcementFileRmdirSeccomp
            }
            _ => return Ok(None),
        };
        if !trace_runtime.get_trace(trace_id).is_some_and(|entry| {
            entry
                .sensor_plan
                .collectors
                .iter()
                .any(|collector| collector.capabilities.contains(&capability))
        }) {
            return Ok(None);
        }
        let rule = self.rules.find_path(request.operation, &path).cloned();
        let decision = self.decide_mutation(
            trace_id,
            process,
            processes,
            control_plugins,
            request.operation,
            &path,
            rule.as_ref(),
        )?;
        if decision.decision == EnforcementDecision::Deny {
            continuation.deny_errno(libc::EACCES)?;
        } else {
            continuation.continue_now()?;
        }
        Ok(outcome_draft(
            trace_id,
            process,
            decision,
            self.audit_enabled,
            request.operation,
            None,
            Some(path.display().to_string()),
            None,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn decide_mutation<'a>(
        &mut self,
        trace_id: TraceId,
        process: ProcessIdentity,
        processes: &dyn ProcessIdentityLookup,
        control_plugins: &ControlPluginRuntime,
        operation: FilePolicyOperation,
        path: &Path,
        rule: Option<&'a EnforcementRule>,
    ) -> Result<Decision<'a>, ControlError> {
        let Some(rule) = rule else {
            return Ok(Decision {
                decision: self.default_decision,
                rule: None,
                source: DecisionSource::Default,
            });
        };
        match &rule.decision {
            RuleDecision::Local(decision) => Ok(Decision {
                decision: *decision,
                rule: Some(rule),
                source: DecisionSource::Rule,
            }),
            RuleDecision::SyncPlugin {
                instance_id,
                timeout_ms,
                concurrency_limit,
                fallback,
            } => self.decide_mutation_with_plugin(
                trace_id,
                process,
                processes,
                control_plugins,
                operation,
                path,
                rule,
                instance_id,
                *timeout_ms,
                *concurrency_limit,
                *fallback,
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn decide_mutation_with_plugin<'a>(
        &mut self,
        trace_id: TraceId,
        process: ProcessIdentity,
        processes: &dyn ProcessIdentityLookup,
        control_plugins: &ControlPluginRuntime,
        operation: FilePolicyOperation,
        path: &Path,
        rule: &'a EnforcementRule,
        instance_id: &str,
        timeout_ms: u64,
        concurrency_limit: u32,
        fallback: EnforcementDecision,
    ) -> Result<Decision<'a>, ControlError> {
        let cache_key = ReusableDecisionKey {
            trace_id,
            rule_id: rule.rule_id.clone(),
            operation,
        };
        if let Some(cached) = self.reusable_decisions.get(&cache_key) {
            return Ok(Decision {
                decision: cached.decision,
                rule: Some(rule),
                source: DecisionSource::SyncPluginCache {
                    instance_id: instance_id.to_string(),
                },
            });
        }
        let in_flight = self
            .in_flight_by_rule
            .get(&rule.rule_id)
            .copied()
            .unwrap_or_default();
        if in_flight >= concurrency_limit {
            return Ok(fallback_decision(
                rule,
                instance_id,
                timeout_ms,
                concurrency_limit,
                fallback,
                SyncPluginFallbackReason::ConcurrencyLimit,
                None,
                Some(in_flight),
            ));
        }
        let instance_in_flight = self
            .in_flight_by_instance
            .get(instance_id)
            .copied()
            .unwrap_or_default();
        let instance_limit = control_plugins
            .instance_concurrency_limit(instance_id)
            .unwrap_or(concurrency_limit);
        if instance_in_flight >= instance_limit {
            return Ok(Decision {
                decision: fallback,
                rule: Some(rule),
                source: DecisionSource::SyncPluginFallback {
                    instance_id: instance_id.to_string(),
                    timeout_ms,
                    concurrency_limit,
                    reason: SyncPluginFallbackReason::PluginInstanceConcurrencyLimit,
                    error: None,
                    in_flight: None,
                    instance_concurrency_limit: Some(instance_limit),
                    instance_in_flight: Some(instance_in_flight),
                    fallback,
                },
            });
        }
        reserve_in_flight(&mut self.in_flight_by_rule, &rule.rule_id)
            .map_err(|message| ControlError::new("file_enforcement", message))?;
        if let Err(message) = reserve_in_flight(&mut self.in_flight_by_instance, instance_id) {
            release_in_flight(&mut self.in_flight_by_rule, &rule.rule_id);
            return Err(ControlError::new("file_enforcement", message));
        }
        let request = control_decision_request(
            trace_id,
            &process,
            processes,
            rule,
            operation,
            path.to_str(),
        )
        .map_err(|message| ControlError::new("file_enforcement", message));
        let response = request.and_then(|request| {
            catch_unwind(AssertUnwindSafe(|| {
                control_plugins.decide(
                    instance_id,
                    request,
                    ControlDecisionBudget {
                        timeout_ms: Some(timeout_ms),
                    },
                )
            }))
            .map_err(|_| ControlError::new("file_enforcement", "control plugin panicked"))?
            .map_err(|error| {
                ControlError::new(
                    "file_enforcement",
                    format!("{}: {}", error.code, error.message),
                )
            })
        });
        release_in_flight(&mut self.in_flight_by_rule, &rule.rule_id);
        release_in_flight(&mut self.in_flight_by_instance, instance_id);
        match response {
            Ok(response) if control_plugins.is_instance_active(instance_id) => {
                let decision = match response.verdict {
                    ControlVerdict::Allow => EnforcementDecision::Allow,
                    ControlVerdict::Deny => EnforcementDecision::Deny,
                };
                if response.scope == DecisionScope::Reusable {
                    self.reusable_decisions
                        .insert(cache_key, CachedDecision { decision });
                }
                Ok(Decision {
                    decision,
                    rule: Some(rule),
                    source: DecisionSource::SyncPlugin {
                        instance_id: instance_id.to_string(),
                        timeout_ms,
                        concurrency_limit,
                        scope: response.scope,
                        reason: response.reason,
                    },
                })
            }
            Ok(_) => Ok(fallback_decision(
                rule,
                instance_id,
                timeout_ms,
                concurrency_limit,
                EnforcementDecision::Deny,
                SyncPluginFallbackReason::PluginError,
                Some("control plugin unloaded during file-policy decision".to_string()),
                None,
            )),
            Err(error) => Ok(fallback_decision(
                rule,
                instance_id,
                timeout_ms,
                concurrency_limit,
                fallback,
                SyncPluginFallbackReason::PluginError,
                Some(error.message),
                None,
            )),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fallback_decision<'a>(
    rule: &'a EnforcementRule,
    instance_id: &str,
    timeout_ms: u64,
    concurrency_limit: u32,
    fallback: EnforcementDecision,
    reason: SyncPluginFallbackReason,
    error: Option<String>,
    in_flight: Option<u32>,
) -> Decision<'a> {
    Decision {
        decision: fallback,
        rule: Some(rule),
        source: DecisionSource::SyncPluginFallback {
            instance_id: instance_id.to_string(),
            timeout_ms,
            concurrency_limit,
            reason,
            error,
            in_flight,
            instance_concurrency_limit: None,
            instance_in_flight: None,
            fallback,
        },
    }
}

struct MutationRequest {
    pid: u32,
    operation: FilePolicyOperation,
    path_address: u64,
    dirfd: Option<i32>,
}

impl MutationRequest {
    fn from_notification(
        notification: &libc::seccomp_notif,
        configured: &BTreeSet<EnforcementSeccompSyscall>,
    ) -> Option<Self> {
        let Some(kernel_syscall) = KernelFileSeccompSyscall::from_seccomp(&notification.data)
        else {
            return None;
        };
        if !configured.contains(&kernel_syscall.configured()) {
            return None;
        }
        Some(Self {
            pid: notification.pid,
            operation: match kernel_syscall.configured() {
                EnforcementSeccompSyscall::Mkdir => FilePolicyOperation::Mkdir,
                EnforcementSeccompSyscall::Rmdir => FilePolicyOperation::Rmdir,
            },
            path_address: notification.data.args[kernel_syscall.path_argument()],
            dirfd: kernel_syscall
                .dirfd_argument()
                .map(|index| notification.data.args[index] as u32 as i32),
        })
    }

    fn absolute_path(&self, path_max_bytes: u32) -> Result<Option<PathBuf>, ControlError> {
        let path = read_c_string(self.pid, self.path_address, path_max_bytes)?;
        if path.truncated {
            return Err(ControlError::new(
                "file_enforcement_path",
                "seccomp path exceeded enforcement.seccomp_path_max_bytes",
            ));
        }
        let Some(raw_path) = path.value.filter(|path| !path.is_empty()) else {
            return Ok(None);
        };
        match TraceePath::new(self.pid)
            .and_then(|paths| paths.directory_entry(&raw_path, self.dirfd))
        {
            Ok(path) => Ok(Some(path)),
            Err(error) if target_exited(&error) => Ok(None),
            Err(error) => Err(ControlError::new(
                "file_enforcement_path",
                error.to_string(),
            )),
        }
    }
}

fn traced_process(
    trace_runtime: &TraceRuntime,
    processes: &dyn ProcessIdentityLookup,
    identity_reader: &dyn ProcessIdentityReader,
    task_id: u32,
) -> Result<Option<(TraceId, ProcessIdentity)>, ControlError> {
    // Membership belongs to the thread group; path and fd lookup retain the original TID.
    let task = match identity_reader.read_task_process(task_id) {
        Ok(task) => task,
        // A notifying thread can exit before its procfs status is opened.
        Err(TaskLookupError::NotFound { .. }) => return Ok(None),
        Err(error) => {
            return Err(ControlError::new(
                "file_enforcement_identity",
                format!("{error:?}"),
            ));
        }
    };
    Ok(TraceIdentityResolver::new(trace_runtime, processes)
        .read_and_match_pid(
            identity_reader,
            task.process_pid,
            "file_enforcement_identity",
        )?
        .filter(|resolved| resolved.is_capturable())
        .map(|resolved| (resolved.trace_id, resolved.process)))
}
