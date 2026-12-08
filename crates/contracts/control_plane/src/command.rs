//! Control-plane command contracts.

use std::collections::BTreeSet;
use std::os::fd::RawFd;
use std::path::PathBuf;

use agent_lifecycle_contract::{TurnLifecycleKind, UserInteractionState, WorkKind, WorkState};
use model_core::binary_identity::BinaryIdentity;
use model_core::ids::{ProfileName, RequestId, TraceId, TraceName};
use model_core::process::NamespaceIdentity;

use crate::checkpoint::{CheckpointCommand, LaunchCheckpointConfig};
use crate::selector::TraceSelector;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessRef {
    pub namespace_pid: u32,
    pub pid_namespace: NamespaceIdentity,
}

impl ProcessRef {
    pub fn new(namespace_pid: u32, pid_namespace: NamespaceIdentity) -> Self {
        Self {
            namespace_pid,
            pid_namespace,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeploymentPermissionMode {
    Auto,
    Required,
    Disabled,
}

impl DeploymentPermissionMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Required => "required",
            Self::Disabled => "disabled",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolveLaunchPermissionsCommand {
    pub request_id: RequestId,
    pub profile_name: ProfileName,
    pub host_ebpf: DeploymentPermissionMode,
    pub seccomp_notify: DeploymentPermissionMode,
    pub seccomp_notify_available: bool,
    pub seccomp_notify_detail: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolveLaunchTlsPlanCommand {
    pub request_id: RequestId,
    pub binary: PathBuf,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchTlsProbePlan {
    pub target: PathBuf,
    pub target_identity: BinaryIdentity,
    pub binary: PathBuf,
    pub binary_identity: BinaryIdentity,
    pub provider: String,
    pub points: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchTarget {
    /// Executable path in the stopped child's filesystem.
    pub executable: PathBuf,
    /// Additional executables to prepare before the child starts.
    pub candidates: Vec<PathBuf>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrackAddCommand {
    pub request_id: RequestId,
    pub root: ProcessRef,
    pub display_name: TraceName,
    pub profile_name: ProfileName,
    pub tags: BTreeSet<String>,
    pub launch_mode: bool,
    pub launch_target: Option<LaunchTarget>,
    pub tls_probe_plans: Vec<LaunchTlsProbePlan>,
    /// Present when the launch protects files with checkpoints.
    pub checkpoint: Option<LaunchCheckpointConfig>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegisterSeccompListenerCommand {
    pub request_id: RequestId,
    pub trace_id: TraceId,
    pub target: ProcessRef,
    pub listener_fd: Option<RawFd>,
}

/// Exit handshake requested by a launcher: the daemon holds the `TrackRemove`
/// reply until the trace has been finalized and the records published so far have
/// been sent by the export consumers, or until the deadline passed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TrackRemoveSettle {
    pub deadline_ms: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrackRemoveCommand {
    pub request_id: RequestId,
    pub selector: TraceSelector,
    /// `None` answers as soon as the root is removed.
    pub settle: Option<TrackRemoveSettle>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ListTracesCommand {
    pub request_id: RequestId,
    pub selector: Option<TraceSelector>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DoctorCommand {
    pub request_id: RequestId,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FsmRebuildCommand {
    pub request_id: RequestId,
}

/// Authoritative root-task lifecycle transition reported by an agent host.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportTurnLifecycleCommand {
    pub request_id: RequestId,
    pub trace_id: TraceId,
    pub session_id: String,
    pub task_id: String,
    pub kind: TurnLifecycleKind,
    pub observed_at: std::time::SystemTime,
}

/// Authoritative user-wait transition reported by an agent host.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportUserInteractionCommand {
    pub request_id: RequestId,
    pub trace_id: TraceId,
    pub session_id: String,
    pub task_id: String,
    pub interaction_id: String,
    pub state: UserInteractionState,
    pub observed_at: std::time::SystemTime,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportWorkLifecycleCommand {
    pub request_id: RequestId,
    pub trace_id: TraceId,
    pub session_id: String,
    pub task_id: String,
    pub kind: WorkKind,
    pub state: WorkState,
    pub observed_at: std::time::SystemTime,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportSessionClosedCommand {
    pub request_id: RequestId,
    pub trace_id: TraceId,
    pub session_id: String,
    pub observed_at: std::time::SystemTime,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginListCommand {
    pub request_id: RequestId,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginStatusCommand {
    pub request_id: RequestId,
    pub instance_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginLoadCommand {
    pub request_id: RequestId,
    pub manifest_path: String,
    pub plugin_config_path: Option<String>,
    pub instance_id: String,
    pub host_grants: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginUnloadCommand {
    pub request_id: RequestId,
    pub instance_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginCommandCommand {
    pub request_id: RequestId,
    pub instance_id: String,
    pub argv: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginConfigGetCommand {
    pub request_id: RequestId,
    pub instance_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginConfigValidateCommand {
    pub request_id: RequestId,
    pub instance_id: String,
    pub config_json: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginConfigUpdateCommand {
    pub request_id: RequestId,
    pub instance_id: String,
    pub config_json: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ControlCommand {
    ResolveLaunchPermissions(ResolveLaunchPermissionsCommand),
    ResolveLaunchTlsPlan(ResolveLaunchTlsPlanCommand),
    TrackAdd(TrackAddCommand),
    RegisterSeccompListener(RegisterSeccompListenerCommand),
    TrackRemove(TrackRemoveCommand),
    ListTraces(ListTracesCommand),
    Doctor(DoctorCommand),
    FsmRebuild(FsmRebuildCommand),
    ReportTurnLifecycle(ReportTurnLifecycleCommand),
    ReportUserInteraction(ReportUserInteractionCommand),
    ReportSessionClosed(ReportSessionClosedCommand),
    ReportWorkLifecycle(ReportWorkLifecycleCommand),
    PluginList(PluginListCommand),
    PluginStatus(PluginStatusCommand),
    PluginLoad(PluginLoadCommand),
    PluginUnload(PluginUnloadCommand),
    PluginCommand(PluginCommandCommand),
    PluginConfigGet(PluginConfigGetCommand),
    PluginConfigValidate(PluginConfigValidateCommand),
    PluginConfigUpdate(PluginConfigUpdateCommand),
    Checkpoint(CheckpointCommand),
}
