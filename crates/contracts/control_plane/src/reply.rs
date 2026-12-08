//! Control-plane reply and error contracts.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::SystemTime;

use crate::checkpoint::CheckpointReply;
use crate::command::DeploymentPermissionMode;
use model_core::binary_identity::BinaryIdentity;
use model_core::capability::Capability;
use model_core::ids::{ProfileName, TraceId, TraceName};
use model_core::process::NamespaceIdentity;
use model_core::trace::{TlsEventToken, TraceHealth, TraceLifecycleState};
use plugin_system_contracts::PluginInstanceStatus;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TraceListItem {
    pub trace_id: TraceId,
    pub display_name: TraceName,
    pub root_pid: u32,
    /// Kernel PID namespace captured for the trace root. This query field is
    /// independent of runtime container metadata; authorization additionally
    /// checks the peer's mount namespace.
    pub root_pid_namespace: Option<NamespaceIdentity>,
    /// Runtime container identity resolved by the daemon from the root
    /// process cgroup. `None` means the trace is host-rooted or the runtime
    /// layout did not yield an identity.
    pub root_container_id: Option<String>,
    pub lifecycle_state: TraceLifecycleState,
    pub health: TraceHealth,
    pub tags: BTreeSet<String>,
    pub created_at: SystemTime,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrackAddReply {
    pub trace_id: TraceId,
    pub lifecycle_state: TraceLifecycleState,
    /// Authorizes this Trace's TLS event connections, including after the sender exits.
    pub tls_event_token: TlsEventToken,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchPermissionsReply {
    pub requested_host_ebpf: DeploymentPermissionMode,
    pub requested_seccomp_notify: DeploymentPermissionMode,
    pub selected_host_ebpf: bool,
    pub selected_seccomp_notify: bool,
    pub selected_profile_name: ProfileName,
    pub payload_tls_seccomp: bool,
    pub payload_socket_seccomp: bool,
    pub process_seccomp: bool,
    pub network_control_seccomp: bool,
    pub command_control_seccomp: bool,
    pub file_mkdir_seccomp: bool,
    pub file_rmdir_seccomp: bool,
    pub required_capabilities: Vec<Capability>,
    pub degraded: bool,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchTlsPlanDescriptor {
    pub target: PathBuf,
    pub target_identity: BinaryIdentity,
    pub binary: PathBuf,
    pub binary_identity: BinaryIdentity,
    pub provider: String,
    pub source: String,
    pub points: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LaunchTlsPlanStatus {
    Found(Vec<LaunchTlsPlanDescriptor>),
    Unsupported {
        reason: LaunchTlsPlanUnavailableReason,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum LaunchTlsPlanUnavailableReason {
    NoProbePoints = 1,
    AnalysisRejected = 2,
}

impl LaunchTlsPlanUnavailableReason {
    pub const fn code(self) -> u8 {
        self as u8
    }
}

impl TryFrom<u8> for LaunchTlsPlanUnavailableReason {
    type Error = ();

    fn try_from(code: u8) -> Result<Self, Self::Error> {
        match code {
            1 => Ok(Self::NoProbePoints),
            2 => Ok(Self::AnalysisRejected),
            _ => Err(()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchTlsPlanReply {
    pub status: LaunchTlsPlanStatus,
    pub cache_hit: bool,
    pub resolve_elapsed_micros: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DoctorReply {
    pub available_collectors: Vec<String>,
    pub loaded_policy_plugins: Vec<String>,
    pub storage_ready: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginCommandReply {
    pub instance_id: String,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginConfigReply {
    pub instance_id: String,
    pub plugin_id: String,
    pub editable: bool,
    pub config_json: String,
    pub schema_json: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginConfigValidationReply {
    pub instance_id: String,
    pub valid: bool,
    pub errors: Vec<String>,
}

/// Outcome of the exit handshake requested with `TrackRemoveCommand::settle`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrackSettleReply {
    /// The trace reached finalization before the reply was sent.
    pub finalized: bool,
    /// `no_consumer`, `flushed`, `failed` or `timeout`.
    pub export_state: String,
    /// Records the export sinks sent while flushing for this request.
    pub flushed_records: u64,
    /// The deadline passed before the requested stage completed.
    pub timed_out: bool,
    /// Human-readable reason when a stage failed or timed out; empty otherwise.
    pub detail: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ControlReply {
    LaunchPermissions(LaunchPermissionsReply),
    LaunchTlsPlan(LaunchTlsPlanReply),
    TrackAdded(TrackAddReply),
    SeccompListenerRegistered,
    TrackRemoved,
    TrackSettled(TrackSettleReply),
    TraceList(Vec<TraceListItem>),
    Doctor(DoctorReply),
    FsmRebuild(FsmRebuildReply),
    TurnLifecycleRecorded,
    UserInteractionRecorded,
    SessionClosedRecorded,
    WorkLifecycleRecorded,
    PluginList(Vec<PluginInstanceStatus>),
    PluginStatus(PluginInstanceStatus),
    PluginCommand(PluginCommandReply),
    PluginConfig(PluginConfigReply),
    PluginConfigValidation(PluginConfigValidationReply),
    Checkpoint(CheckpointReply),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ControlError {
    pub code: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FsmRebuildState {
    Accepted,
    AlreadyBuilding,
}

impl FsmRebuildState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::AlreadyBuilding => "already_building",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "accepted" => Some(Self::Accepted),
            "already_building" => Some(Self::AlreadyBuilding),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FsmRebuildReply {
    pub state: FsmRebuildState,
}

impl ControlError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}
