//! Capabilities used by the daemon host to dispatch and schedule application work.

use super::*;

/// Result of advancing a launch; a waiting operation owns all temporary resources.
pub enum LaunchAttachmentStep<T> {
    Waiting(T),
    Ready(TrackAddReply),
}

pub trait AttachService {
    type LaunchOperation;
    /// Validates a launch and starts collection preparation without waiting for analysis.
    fn begin_launch(
        &mut self,
        traces: &mut trace_runtime::TraceRuntime,
        command: TrackAddCommand,
        pidfd: OwnedFd,
    ) -> Result<LaunchAttachmentStep<Self::LaunchOperation>, ControlError>;
    /// Polls preparation and completes admission once ready. Failure drops temporary resources.
    fn advance_launch(
        &mut self,
        traces: &mut trace_runtime::TraceRuntime,
        operation: Self::LaunchOperation,
    ) -> Result<LaunchAttachmentStep<Self::LaunchOperation>, ControlError>;
    /// Descriptor remains valid while the caller owns this waiting operation.
    fn launch_poll_fd(operation: &Self::LaunchOperation) -> RawFd;

    fn fsm(&self) -> Option<std::sync::Arc<crate::services::fsm::FsmService>>;
    fn process_record(&self, process: ProcessIdentity) -> Result<ProcessRecord, ControlError>;
    fn host_pid_for_process(&self, process: ProcessIdentity) -> Result<u32, ControlError> {
        self.process_record(process)?
            .host
            .map(|host| host.pid)
            .ok_or_else(|| {
                ControlError::new(
                    "process_host_pid",
                    format!("process {} has no host PID", process.get()),
                )
            })
    }
    /// Starts or stops watching a Trace for another daemon service. Stopping also ends the
    /// response waits of its processes.
    fn watch_trace(&mut self, trace_id: model_core::ids::TraceId, watch: bool);
    /// LLM requests of watched Traces whose responses wait for release.
    fn take_llm_requests(&mut self) -> Vec<crate::services::attach::HeldLlmRequest>;
    /// Lets the response of a held LLM request reach the Agent.
    fn release_response(&mut self, hold: u64);
    fn resolve_launch_permissions(
        &mut self,
        command: &control_contract::command::ResolveLaunchPermissionsCommand,
        host_ebpf_available: bool,
    ) -> Result<control_contract::reply::LaunchPermissionsReply, ControlError>;
    fn host_ebpf_available_for_profile(&self, profile_name: &ProfileName) -> bool;
    fn resolve_launch_tls_plan(
        &mut self,
        command: &control_contract::command::ResolveLaunchTlsPlanCommand,
        path_view_pid: u32,
    ) -> Result<LaunchTlsPlanReply, ControlError>;
    fn attach_existing(
        &mut self,
        trace_runtime: &mut trace_runtime::TraceRuntime,
        command: &control_contract::command::TrackAddCommand,
    ) -> Result<TrackAddReply, ControlError>;
    fn attach_launch(
        &mut self,
        _trace_runtime: &mut trace_runtime::TraceRuntime,
        _command: &control_contract::command::TrackAddCommand,
        _pidfd: OwnedFd,
    ) -> Result<TrackAddReply, ControlError> {
        Err(ControlError::new(
            "launch_pidfd",
            "attach service does not implement pidfd launch registration",
        ))
    }
    fn drain_live_events(
        &mut self,
        trace_runtime: &mut trace_runtime::TraceRuntime,
    ) -> Result<(), ControlError>;
    fn event_poll_fds(&self) -> Result<Vec<RawFd>, ControlError>;
    fn background_poll_timeout(&self) -> Result<Option<Duration>, ControlError>;
    fn shutdown(
        &mut self,
        trace_runtime: &mut trace_runtime::TraceRuntime,
    ) -> Result<(), ControlError>;
    fn remove_root(
        &mut self,
        trace_runtime: &mut trace_runtime::TraceRuntime,
        trace_id: model_core::ids::TraceId,
        removed_at: SystemTime,
    ) -> Result<(), ControlError>;
    /// Registers the exit handshake of a removed root. Completed replies are
    /// returned by `take_exit_settle_replies` under the supplied host ticket.
    /// False means the caller must answer immediately.
    fn begin_exit_settle(
        &mut self,
        _trace_id: model_core::ids::TraceId,
        _ticket: u64,
        _settle: control_contract::command::TrackRemoveSettle,
    ) -> bool {
        false
    }
    /// Exit handshakes that completed since the last call.
    fn take_exit_settle_replies(
        &mut self,
    ) -> Vec<(u64, control_contract::reply::TrackSettleReply)> {
        Vec::new()
    }
    fn register_seccomp_listener(
        &mut self,
        trace_runtime: &mut trace_runtime::TraceRuntime,
        command: control_contract::command::RegisterSeccompListenerCommand,
    ) -> Result<(), ControlError>;
    fn report_turn_lifecycle(
        &mut self,
        event: agent_lifecycle_contract::TurnLifecycleEvent,
    ) -> Result<(), ControlError>;
    fn report_work_lifecycle(
        &mut self,
        event: agent_lifecycle_contract::WorkLifecycleEvent,
    ) -> Result<(), ControlError>;
    fn report_session_closed(
        &mut self,
        event: agent_lifecycle_contract::SessionClosedEvent,
    ) -> Result<(), ControlError>;
    fn report_user_interaction(
        &mut self,
        event: agent_lifecycle_contract::UserInteractionEvent,
    ) -> Result<(), ControlError>;
    fn plugin_statuses(&self) -> Vec<PluginInstanceStatus>;
    fn load_plugin(
        &mut self,
        command: control_contract::command::PluginLoadCommand,
    ) -> Result<PluginInstanceStatus, ControlError>;
    fn unload_plugin(&mut self, instance_id: &str) -> Result<PluginInstanceStatus, ControlError>;
    fn handle_plugin_command(
        &mut self,
        command: control_contract::command::PluginCommandCommand,
    ) -> Result<PluginCommandReply, ControlError>;
    fn plugin_config(&self, instance_id: &str) -> Result<PluginConfigReply, ControlError>;
    fn validate_plugin_config(
        &self,
        instance_id: &str,
        config_json: &str,
    ) -> Result<PluginConfigValidationReply, ControlError>;
    fn update_plugin_config(
        &mut self,
        instance_id: &str,
        config_json: &str,
    ) -> Result<PluginConfigReply, ControlError>;
}

pub trait AttachDebugService {
    fn ebpf_debug_snapshot(
        &self,
        pid: u32,
    ) -> Result<ebpf_collector::EbpfCollectorDebugSnapshot, ControlError>;
}
