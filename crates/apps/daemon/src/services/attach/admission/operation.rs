//! Convert control inputs and assemble the complete core admission operation.

use super::*;
use collector_binding::DynamicTlsProbePlan;
use collector_instance::TlsPreparationInput;
use process_identity::ProcessTargetError;
use std::os::fd::OwnedFd;
use trace_runtime::TraceRuntime;

impl StorageAttachService {
    fn attachment_request(
        &self,
        command: &TrackAddCommand,
        launch_pidfd: Option<OwnedFd>,
    ) -> Result<AttachmentRequest, ControlError> {
        if command.launch_mode != command.launch_target.is_some() {
            return Err(ControlError::new(
                "launch_target",
                "a launch target is required for launch registration and must be absent for attach",
            ));
        }
        if !command.launch_mode && self.profiles.is_launch_only_profile(&command.profile_name) {
            return Err(ControlError::new(
                "launch_admission",
                "deployment-derived profiles require a daemon launch permission admission",
            ));
        }
        let profile = self
            .profiles
            .capture_profile(&command.profile_name)
            .ok_or_else(|| {
                ControlError::new("unknown_profile", "capture profile does not exist")
            })?;
        Ok(AttachmentRequest {
            target: ProcessSelector {
                namespace_pid: command.root.namespace_pid,
                pid_namespace: command.root.pid_namespace.clone(),
            },
            display_name: command.display_name.clone(),
            tags: command.tags.clone(),
            host_id: self.host_id.clone(),
            profile: CaptureProfileSnapshot::from_profile(profile, SystemTime::now()),
            mode: if command.launch_mode {
                AdmissionMode::StoppedLaunch
            } else {
                AdmissionMode::ExistingProcess
            },
            launch_pidfd,
            tls: TlsPreparationInput {
                candidates: command
                    .launch_target
                    .iter()
                    .flat_map(|target| {
                        std::iter::once(&target.executable).chain(&target.candidates)
                    })
                    .cloned()
                    .collect(),
                plans: command
                    .tls_probe_plans
                    .iter()
                    .map(|plan| DynamicTlsProbePlan {
                        target: plan.target.clone(),
                        target_identity: plan.target_identity.clone(),
                        binary: plan.binary.clone(),
                        binary_identity: plan.binary_identity.clone(),
                        provider: plan.provider.clone(),
                        points: plan.points.clone(),
                    })
                    .collect(),
            },
        })
    }

    fn begin_attachment_request(
        &mut self,
        traces: &mut TraceRuntime,
        request: AttachmentRequest,
    ) -> Result<LaunchAttachmentStep<PendingLaunchAttachment>, ControlError> {
        let collector_name = self.collector_name();
        let progress = AttachRuntime::new(
            traces,
            &self.launch_seccomp_requirements,
            &collector_name,
            AdmissionComponents {
                collector: &mut self.collector,
                resources: &mut self.resource_metrics,
                processes: &mut self.processes,
                preparation: &mut self.tls_sync,
                persistence: &mut ScopePersistenceAdapter {
                    storage: self.storage.as_mut(),
                },
            },
        )
        .begin_attachment(request)
        .map_err(Self::attachment_error)?;
        Ok(self.attachment_reply(progress))
    }

    pub(super) fn begin_launch_attachment(
        &mut self,
        traces: &mut TraceRuntime,
        command: TrackAddCommand,
        pidfd: OwnedFd,
    ) -> Result<LaunchAttachmentStep<PendingLaunchAttachment>, ControlError> {
        let request = self.attachment_request(&command, Some(pidfd))?;
        self.begin_attachment_request(traces, request)
    }

    pub(super) fn advance_launch_attachment(
        &mut self,
        traces: &mut TraceRuntime,
        operation: PendingLaunchAttachment,
    ) -> Result<LaunchAttachmentStep<PendingLaunchAttachment>, ControlError> {
        let collector_name = self.collector_name();
        let progress = AttachRuntime::new(
            traces,
            &self.launch_seccomp_requirements,
            &collector_name,
            AdmissionComponents {
                collector: &mut self.collector,
                resources: &mut self.resource_metrics,
                processes: &mut self.processes,
                preparation: &mut self.tls_sync,
                persistence: &mut ScopePersistenceAdapter {
                    storage: self.storage.as_mut(),
                },
            },
        )
        .advance_attachment(operation)
        .map_err(Self::attachment_error)?;
        Ok(self.attachment_reply(progress))
    }

    fn attachment_reply(
        &mut self,
        progress: AttachmentProgress<crate::services::tls_sync::PendingTlsPreparation>,
    ) -> LaunchAttachmentStep<PendingLaunchAttachment> {
        match progress {
            AttachmentProgress::Waiting(operation) => LaunchAttachmentStep::Waiting(operation),
            AttachmentProgress::Ready(completed) => {
                LaunchAttachmentStep::Ready(self.admission_reply(
                    completed.admitted,
                    completed.launch_mode,
                    completed.bootstrap_message,
                ))
            }
        }
    }

    /// Direct synchronous callers wait on the same opaque operation. Socket launches
    /// are scheduled by the host and never enter this blocking compatibility entry.
    pub(super) fn attach_command(
        &mut self,
        traces: &mut TraceRuntime,
        command: &TrackAddCommand,
        launch_pidfd: Option<OwnedFd>,
    ) -> Result<TrackAddReply, ControlError> {
        let request = self.attachment_request(command, launch_pidfd)?;
        let mut progress = self.begin_attachment_request(traces, request)?;
        loop {
            match progress {
                LaunchAttachmentStep::Ready(reply) => return Ok(reply),
                LaunchAttachmentStep::Waiting(operation) => {
                    Self::wait_for_preparation(&operation)?;
                    if let Err(error) = self.drain_live_events_impl(traces) {
                        tracing::warn!(code = %error.code, message = %error.message, "Live event processing failed during launch preparation");
                    }
                    progress = self.advance_launch_attachment(traces, operation)?;
                }
            }
        }
    }

    fn wait_for_preparation(operation: &PendingLaunchAttachment) -> Result<(), ControlError> {
        let mut descriptor = libc::pollfd {
            fd: operation.poll_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        loop {
            // The owned operation retains the descriptor until this call returns.
            if unsafe { libc::poll(&mut descriptor, 1, -1) } >= 0 {
                return Ok(());
            }
            let error = std::io::Error::last_os_error();
            if error.kind() != std::io::ErrorKind::Interrupted {
                return Err(ControlError::new("tls_sync_plan_worker", error.to_string()));
            }
        }
    }

    fn attachment_error(
        error: AttachmentFailure<ProcessTargetObservationError<String, storage_core::StorageError>>,
    ) -> ControlError {
        match error {
            AttachmentFailure::Target(ProcessTargetError::Resolution(message))
            | AttachmentFailure::Observation(ProcessTargetObservationError::Target(
                ProcessTargetError::Resolution(message),
            )) => ControlError::new("pid_resolution", message),
            AttachmentFailure::Target(ProcessTargetError::LaunchDescriptor(message))
            | AttachmentFailure::Observation(ProcessTargetObservationError::Target(
                ProcessTargetError::LaunchDescriptor(message),
            )) => ControlError::new("launch_pidfd", message),
            AttachmentFailure::Observation(ProcessTargetObservationError::Tree(
                ProcessTreeObservationError::Snapshot(error),
            )) => ControlError::new("snapshot", error),
            AttachmentFailure::Observation(ProcessTargetObservationError::Tree(
                ProcessTreeObservationError::Registration(error),
            )) => ProcessErrorMapper::registration_error(
                error,
                "process_identity_resolution",
                "process_id_block_install",
            ),
            AttachmentFailure::Trace(error) => {
                ControlError::new("create_trace", format!("{error:?}"))
            }
            AttachmentFailure::Admission(error) => {
                ControlError::new(error.stage(), error.to_string())
            }
            AttachmentFailure::Completion(error) => ControlError::new(error.stage, error.message),
        }
    }
}
