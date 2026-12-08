//! Start a trace from the process component's complete target observation.

use super::AttachRuntime;
use crate::contracts::{AttachmentFailure, PlannedAttachment, StartedAttachment};
use collector_instance::TlsPreparation;
use model_core::diagnostics::DiagnosticKind;
use process_identity::{ProcessIdentityLookup, ProcessTargetObserver, ProcessTargetResolver};
use std::os::fd::{AsFd, OwnedFd};
use std::time::SystemTime;
use trace_runtime::{commands::TrackTraceRequest, contracts::BeginTraceAdmission};

impl<P, C> AttachRuntime<'_, P, C>
where
    P: ProcessTargetObserver + ProcessTargetResolver + ProcessIdentityLookup,
    C: TlsPreparation,
{
    /// Observes and registers the target through Process, then creates a Starting
    /// trace through Trace. Observation failure allocates no trace; registration
    /// facts remain owned by Process when a later operation fails.
    pub(super) fn start_trace(
        &mut self,
        request: PlannedAttachment,
    ) -> Result<(StartedAttachment, Option<OwnedFd>), AttachmentFailure<P::Error>> {
        let observed = self
            .components
            .processes
            .observe_target(
                &request.target,
                request.launch_pidfd.as_ref().map(AsFd::as_fd),
            )
            .map_err(AttachmentFailure::Observation)?;
        let (root_container_id, root_pod_uid) = observed
            .container
            .map(|container| (Some(container.container_id), container.pod_uid))
            .unwrap_or((None, None));
        let trace_id = self
            .traces
            .begin_admission(BeginTraceAdmission {
                metadata: TrackTraceRequest {
                    root_identity: observed.tree.root_identity,
                    root_pid_namespace: observed
                        .root
                        .namespace
                        .as_ref()
                        .map(|ns| ns.pid_namespace.clone()),
                    root_container_id,
                    root_pod_uid,
                    root_host_id: request.host_id,
                    root_working_directory: observed.tree.root_working_directory,
                    display_name: request.display_name,
                    profile_snapshot: request.plan.profile,
                    tags: request.tags,
                    created_at: SystemTime::now(),
                },
                sensor_plan: request.plan.sensor_plan,
                descendants: observed.tree.descendants,
                observed_at: observed.tree.captured_at,
            })
            .map_err(AttachmentFailure::Trace)?;
        Ok((
            StartedAttachment {
                trace_id,
                root: observed.root,
                root_namespace_pid: request.target.namespace_pid,
                processes: observed.tree.process_records,
                bootstrap_kind: if observed.tree.has_unresolved_parents {
                    DiagnosticKind::BootstrapPartial
                } else {
                    DiagnosticKind::BootstrapGap
                },
                mode: request.plan.mode,
                host_collector_requests: request.plan.host_collector_requests,
            },
            request.launch_pidfd,
        ))
    }
}
