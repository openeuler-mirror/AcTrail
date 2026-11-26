//! Sequence resource admission, collection, durable trace commit and resource activation.

use super::AttachRuntime;
use crate::contracts::{
    AdmissionMode, AdmissionPersistence, AttachmentError, PreparedAttachment, StartedAttachment,
};
use collector_binding::{PreparedTraceBinding, TraceBindingRequest, TraceBindingTarget};
use collector_instance::TlsPreparation;
use model_core::trace::TraceLifecycleState;
use process_identity::{ProcessIdentityLookup, ProcessTargetObserver, ProcessTargetResolver};
use resource_profiling::contracts::ResourceBindingRecords;
use std::time::SystemTime;
use trace_runtime::contracts::{
    AdmittedTrace, TraceAdmission, TraceAdmissionError, TraceAdmissionRecords,
    TraceAdmissionRepository,
};

impl<P, C> AttachRuntime<'_, P, C>
where
    P: ProcessTargetObserver + ProcessTargetResolver + ProcessIdentityLookup,
    C: TlsPreparation,
{
    /// Commits a snapshot-only trace. No collector or resource binding is created.
    pub(super) fn complete_snapshot(
        &mut self,
        started: StartedAttachment,
    ) -> Result<AdmittedTrace, AttachmentError> {
        self.traces
            .complete_admission(
                TraceAdmission {
                    trace_id: started.trace_id,
                    processes: started.processes,
                    launch_mode: started.mode == AdmissionMode::StoppedLaunch,
                    bootstrap_kind: started.bootstrap_kind,
                    started_at: SystemTime::now(),
                },
                &mut AdmissionRepository {
                    persistence: self.components.persistence,
                    bindings: ResourceBindingRecords::default(),
                },
            )
            .map_err(|error| match error {
                TraceAdmissionError::Activate(error) => {
                    AttachmentError::new("activate_trace", format!("{error:?}"))
                }
                TraceAdmissionError::MissingTrace => {
                    AttachmentError::new("trace_missing", "trace is missing during admission")
                }
                TraceAdmissionError::Persistence(error) => error,
            })
    }

    /// Completes one Starting trace using the existing long-lived components.
    /// Failure marks the trace Failed, aborts resources and unbinds a collector
    /// acquired by this call. Final collector events remain available for polling.
    pub(super) fn complete_attachment(
        &mut self,
        request: PreparedAttachment<'_>,
    ) -> Result<AdmittedTrace, AttachmentError> {
        let components = &mut self.components;
        let PreparedAttachment {
            started,
            launch_pidfd,
            tls_plans,
        } = request;
        let trace_id = started.trace_id;
        let launch_mode = started.mode == AdmissionMode::StoppedLaunch;
        let mut collector_bound = false;
        let mut trace_committed = false;
        let result = (|| {
            let trace = self.traces.trace_record(trace_id).ok_or_else(|| {
                AttachmentError::new("trace_missing", "trace is missing during admission")
            })?;
            let workload = resource_profiling::WorkloadTarget::from_trace_record(
                trace,
                self.traces.has_capability(
                    trace_id,
                    &model_core::capability::Capability::ResourceMetrics,
                ),
            );
            let coordinates = started.root.host.as_ref().ok_or_else(|| {
                AttachmentError::new("pid_resolution", "root host PID is missing")
            })?;
            let scope =
                components
                    .resources
                    .admit_stopped_launch(&workload, coordinates, launch_mode)?;
            if !started.host_collector_requests.is_empty() {
                let members = self
                    .traces
                    .capturable_processes(trace_id)
                    .map(|identity| {
                        components
                            .processes
                            .record(identity)
                            .cloned()
                            .ok_or_else(|| {
                                AttachmentError::new(
                                    "process_registry",
                                    format!("missing process record {}", identity.get()),
                                )
                            })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let binding = TraceBindingRequest {
                    trace_id,
                    root_identity: workload.root,
                    root_observation: started.root.clone(),
                    root_namespace_pid: started.root_namespace_pid,
                    requested_capabilities: started.host_collector_requests,
                };
                let target = if launch_mode {
                    TraceBindingTarget::Launch(launch_pidfd.ok_or_else(|| {
                        AttachmentError::new(
                            "launch_pidfd",
                            "eBPF launch attach requires an SCM_RIGHTS pidfd",
                        )
                    })?)
                } else {
                    TraceBindingTarget::Existing
                };
                components
                    .collector
                    .bind_prepared_trace(PreparedTraceBinding {
                        binding: &binding,
                        target,
                        tls_plans: tls_plans,
                        members,
                    })?;
                collector_bound = true;
            }
            if scope.is_none() && !launch_mode {
                components.resources.admit_binding(&workload, coordinates)?;
            }
            let bindings = components.resources.binding_records(trace_id);
            let admission = TraceAdmission {
                trace_id,
                processes: started.processes,
                launch_mode,
                bootstrap_kind: started.bootstrap_kind,
                started_at: SystemTime::now(),
            };
            let admitted = self
                .traces
                .complete_admission(
                    admission,
                    &mut AdmissionRepository {
                        persistence: components.persistence,
                        bindings,
                    },
                )
                .map_err(|error| match error {
                    TraceAdmissionError::Activate(error) => {
                        AttachmentError::new("activate_trace", format!("{error:?}"))
                    }
                    TraceAdmissionError::MissingTrace => {
                        AttachmentError::new("trace_missing", "trace is missing during admission")
                    }
                    TraceAdmissionError::Persistence(error) => error,
                })?;
            trace_committed = true;
            components.resources.complete_admission(
                trace_id,
                scope.as_ref(),
                components.persistence,
            )?;
            Ok(admitted)
        })();
        result.map_err(|mut error: AttachmentError| {
            // Trace owns its transition. A failed persistence operation already
            // marked it Failed; only failures in other stages request a transition.
            if !self
                .traces
                .trace_record(trace_id)
                .is_some_and(|trace| trace.lifecycle_state == TraceLifecycleState::Failed)
            {
                if let Err(failure) = self.traces.fail_trace(trace_id, SystemTime::now()) {
                    error
                        .message
                        .push_str(&format!("; trace failure transition failed: {failure:?}"));
                }
            }
            if trace_committed {
                if let Some(trace) = self.traces.trace_record(trace_id) {
                    if let Err(failure) = components.persistence.persist_failed_trace(trace) {
                        error.message.push_str(&format!(
                            "; failure persistence failed ({}): {}",
                            failure.stage, failure.message
                        ));
                    }
                }
            }
            components.resources.abort_admission(trace_id);
            if collector_bound {
                if let Err(failure) = components.collector.unbind_trace(trace_id) {
                    error.message.push_str(&format!(
                        "; collector cleanup failed ({}): {}",
                        failure.stage, failure.message
                    ));
                }
            }
            error
        })
    }
}

/// Adapts the atomic admission port to Trace's repository without sharing state.
struct AdmissionRepository<'a> {
    persistence: &'a mut dyn AdmissionPersistence,
    bindings: ResourceBindingRecords,
}
impl TraceAdmissionRepository for AdmissionRepository<'_> {
    type Error = AttachmentError;
    fn persist(&mut self, records: TraceAdmissionRecords) -> Result<(), Self::Error> {
        self.persistence
            .persist_admission(records, std::mem::take(&mut self.bindings))
    }
}
