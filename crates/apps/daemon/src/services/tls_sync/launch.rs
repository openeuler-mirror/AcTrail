//! TLS discovery and pinned probe resources for one admission.

use super::resolver::LaunchPlanLookup;
use super::{PeerRootHandle, PinnedRuntimePath, TlsSyncService};
use collector_binding::DynamicTlsProbePlan;
use collector_instance::{
    CollectorError, PendingPreparation, PreparationProgress, PreparedTlsProbes, TlsPreparation,
    TlsPreparationInput, TlsPreparationRequest,
};
use control_contract::reply::{ControlError, LaunchTlsPlanStatus};
use std::path::PathBuf;

/// Owns one outstanding lookup and the remaining work it will resume.
pub(crate) struct PendingTlsPreparation {
    operation: LaunchTlsPreparation,
    binary: PathBuf,
    lookup: LaunchPlanLookup,
}
impl PendingPreparation for PendingTlsPreparation {
    fn poll_fd(&self) -> std::os::fd::RawFd {
        self.lookup.poll_fd()
    }
}

struct LaunchTlsPreparation {
    host_pid: u32,
    candidates: std::vec::IntoIter<PathBuf>,
    plans: Vec<DynamicTlsProbePlan>,
}

/// Pinned paths and descriptors have one lifetime, ending after binding or failure.
pub(crate) struct PreparedLaunchTls {
    plans: Vec<DynamicTlsProbePlan>,
    _files: Vec<(PinnedRuntimePath, PinnedRuntimePath)>,
}
impl PreparedTlsProbes for PreparedLaunchTls {
    fn plans(&self) -> &[DynamicTlsProbePlan] {
        &self.plans
    }
}

impl TlsPreparation for TlsSyncService {
    type Pending = PendingTlsPreparation;
    type Prepared = PreparedLaunchTls;

    fn requires_preparation(&self, input: &TlsPreparationInput) -> bool {
        !input.plans.is_empty()
            || (self.startup_discovery_enabled() && !input.candidates.is_empty())
    }

    fn begin_preparation(
        &mut self,
        request: TlsPreparationRequest,
    ) -> Result<PreparationProgress<Self::Pending, Self::Prepared>, CollectorError> {
        let candidates = if self.startup_discovery_enabled() {
            request.input.candidates
        } else {
            Vec::new()
        };
        self.submit_preparation(LaunchTlsPreparation {
            host_pid: request.host_pid,
            candidates: candidates.into_iter(),
            plans: request.input.plans,
        })
        .map_err(|error| CollectorError::new(error.code, error.message))
    }

    fn advance_preparation(
        &mut self,
        pending: Self::Pending,
    ) -> Result<PreparationProgress<Self::Pending, Self::Prepared>, CollectorError> {
        self.poll_preparation(pending)
            .map_err(|error| CollectorError::new(error.code, error.message))
    }
}

impl TlsSyncService {
    fn submit_preparation(
        &self,
        mut operation: LaunchTlsPreparation,
    ) -> Result<PreparationProgress<PendingTlsPreparation, PreparedLaunchTls>, ControlError> {
        if let Some(binary) = operation.candidates.next() {
            let resolver = self.resolver.as_ref().ok_or_else(|| {
                ControlError::new("tls_sync_plan", "TLS sync plan resolver is disabled")
            })?;
            let lookup =
                resolver.submit_launch_lookup(&binary, PeerRootHandle::open(operation.host_pid))?;
            return Ok(PreparationProgress::Waiting(PendingTlsPreparation {
                operation,
                binary,
                lookup,
            }));
        }
        // Pin both paths before publishing the descriptors. A failure drops every
        // file already acquired by this preparation.
        let mut prepared = PreparedLaunchTls {
            plans: Vec::new(),
            _files: Vec::new(),
        };
        if !operation.plans.is_empty() {
            let mapper = self.runtime_root_path_mapper(operation.host_pid)?;
            for mut plan in operation.plans {
                let target = mapper.pin(&plan.target)?;
                let binary = mapper.pin(&plan.binary)?;
                plan.target = target.path().to_path_buf();
                plan.binary = binary.path().to_path_buf();
                prepared.plans.push(plan);
                prepared._files.push((target, binary));
            }
        }
        Ok(PreparationProgress::Ready(prepared))
    }

    fn poll_preparation(
        &self,
        pending: PendingTlsPreparation,
    ) -> Result<PreparationProgress<PendingTlsPreparation, PreparedLaunchTls>, ControlError> {
        let Some(reply) = pending.lookup.try_result()? else {
            return Ok(PreparationProgress::Waiting(pending));
        };
        let mut operation = pending.operation;
        match reply.status {
            LaunchTlsPlanStatus::Found(found) => {
                for plan in found {
                    let plan = DynamicTlsProbePlan {
                        target: plan.target,
                        target_identity: plan.target_identity,
                        binary: plan.binary,
                        binary_identity: plan.binary_identity,
                        provider: plan.provider,
                        points: plan.points,
                    };
                    if !operation.plans.contains(&plan) {
                        operation.plans.push(plan);
                    }
                }
            }
            LaunchTlsPlanStatus::Unsupported { reason } => {
                tracing::debug!(binary = %pending.binary.display(), reason = reason.code(), "Launch target has no direct TLS probe plan");
            }
        }
        self.submit_preparation(operation)
    }

    fn startup_discovery_enabled(&self) -> bool {
        self.resolver
            .as_ref()
            .is_some_and(|resolver| resolver.startup_discovery_enabled())
    }
}
