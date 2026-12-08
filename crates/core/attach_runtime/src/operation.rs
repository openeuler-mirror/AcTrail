//! Own the complete admission sequence across asynchronous collection preparation.

use std::os::fd::AsFd;

use collector_binding::DynamicTlsProbePlan;
use collector_instance::{
    PreparationProgress, PreparedTlsProbes, TlsPreparation, TlsPreparationRequest,
};
use process_identity::{ProcessIdentityLookup, ProcessTargetObserver, ProcessTargetResolver};

use super::AttachRuntime;
use crate::contracts::{
    AdmissionMode, AdmissionRequest, AttachmentError, AttachmentFailure, AttachmentOperation,
    AttachmentProgress, AttachmentRequest, CompletedAttachment, PlannedAttachment,
    PreparedAttachment,
};

impl<P, C> AttachRuntime<'_, P, C>
where
    P: ProcessTargetObserver + ProcessTargetResolver + ProcessIdentityLookup,
    C: TlsPreparation,
{
    /// Validates the target and capture plan, prepares collection, then observes and
    /// admits the target. Waiting borrows no components and has no live Trace yet.
    /// Rejection preserves previously registered process facts and existing bindings.
    pub fn begin_attachment(
        &mut self,
        request: AttachmentRequest,
    ) -> Result<AttachmentProgress<C::Pending>, AttachmentFailure<P::Error>> {
        let AttachmentRequest {
            target,
            display_name,
            tags,
            host_id,
            profile,
            mode,
            launch_pidfd,
            mut tls,
        } = request;
        let launch_observation = if mode == AdmissionMode::StoppedLaunch {
            let pidfd = launch_pidfd.as_ref().ok_or_else(|| {
                AttachmentError::new(
                    "launch_pidfd",
                    "launch-mode track-add requires an SCM_RIGHTS pidfd",
                )
            })?;
            Some(
                self.components
                    .processes
                    .verify_launch_target(&target, pidfd.as_fd())
                    .map_err(AttachmentFailure::Target)?,
            )
        } else if launch_pidfd.is_some() {
            return Err(AttachmentError::new(
                "launch_pidfd",
                "pidfd launch registration requires launch_mode=true",
            )
            .into());
        } else {
            None
        };
        let plan = self
            .prepare_admission(AdmissionRequest {
                profile,
                mode,
                has_static_tls_plans: !tls.plans.is_empty(),
            })
            .map_err(AttachmentFailure::Admission)?;
        if plan.host_collector_requests.is_empty() {
            tls.candidates.clear();
        }
        let request = PlannedAttachment {
            target,
            display_name,
            tags,
            host_id,
            plan,
            launch_pidfd,
        };
        if request.plan.is_snapshot_only()
            || !self.components.preparation.requires_preparation(&tls)
        {
            return self
                .finish_prepared(request, &[])
                .map(AttachmentProgress::Ready);
        }
        // Launch already supplied a verified pidfd observation for TLS preparation.
        let observation = match launch_observation {
            Some(observation) => observation,
            None => self
                .components
                .processes
                .resolve_target(&request.target)
                .map_err(AttachmentFailure::Target)?,
        };
        let host_pid = observation
            .host
            .as_ref()
            .ok_or_else(|| AttachmentError::new("pid_resolution", "root host PID is missing"))?
            .pid;
        let progress = self
            .components
            .preparation
            .begin_preparation(TlsPreparationRequest {
                host_pid,
                input: tls,
            })
            .map_err(AttachmentError::from)?;
        self.apply_preparation(request, progress)
    }

    /// Advances collection without blocking. Once prepared, rechecks the launch
    /// descriptor and performs observation, binding, commit and activation together.
    /// A failure drops temporary resources and applies the owning components' cleanup.
    pub fn advance_attachment(
        &mut self,
        operation: AttachmentOperation<C::Pending>,
    ) -> Result<AttachmentProgress<C::Pending>, AttachmentFailure<P::Error>> {
        let progress = self
            .components
            .preparation
            .advance_preparation(operation.preparation)
            .map_err(AttachmentError::from)?;
        self.apply_preparation(operation.request, progress)
    }

    fn apply_preparation(
        &mut self,
        request: PlannedAttachment,
        progress: PreparationProgress<C::Pending, C::Prepared>,
    ) -> Result<AttachmentProgress<C::Pending>, AttachmentFailure<P::Error>> {
        match progress {
            PreparationProgress::Waiting(preparation) => {
                Ok(AttachmentProgress::Waiting(AttachmentOperation {
                    request,
                    preparation,
                }))
            }
            PreparationProgress::Ready(prepared) => {
                // The preparation keeps all probe paths pinned until binding returns.
                self.finish_prepared(request, prepared.plans())
                    .map(AttachmentProgress::Ready)
            }
        }
    }

    fn finish_prepared(
        &mut self,
        request: PlannedAttachment,
        tls_plans: &[DynamicTlsProbePlan],
    ) -> Result<CompletedAttachment, AttachmentFailure<P::Error>> {
        // start_trace observes through pidfd again after preparation, before
        // creating a Trace or changing resource membership.
        let snapshot_only = request.plan.is_snapshot_only();
        let launch_mode = request.plan.mode == AdmissionMode::StoppedLaunch;
        let bootstrap_message = if snapshot_only {
            "snapshot-only attach completed without eBPF coverage guard"
        } else if !request.plan.host_collector_requests.is_empty() {
            "snapshot bootstrap completed before live eBPF tracking and remains gap-marked"
        } else {
            "snapshot bootstrap completed before virtual collector sampling and remains gap-marked"
        };
        let (started, launch_pidfd) = self.start_trace(request)?;
        let admitted = if snapshot_only {
            self.complete_snapshot(started)?
        } else {
            self.complete_attachment(PreparedAttachment {
                started,
                launch_pidfd,
                tls_plans,
            })?
        };
        Ok(CompletedAttachment {
            admitted,
            launch_mode,
            bootstrap_message,
        })
    }
}
