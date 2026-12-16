//! Attach service backed by procfs bootstrap and storage persistence.

use std::collections::{BTreeMap, BTreeSet};
use std::os::fd::{OwnedFd, RawFd};
use std::time::{Duration, Instant, SystemTime};

use attach_runtime::{
    AttachRuntime,
    contracts::{
        AdmissionComponents, AdmissionMode, AttachmentFailure, AttachmentOperation,
        AttachmentProgress, AttachmentRequest,
    },
};

#[path = "attach/admission/operation.rs"]
mod admission;
#[path = "attach/debug.rs"]
mod debug;
#[path = "attach/factory.rs"]
mod factory;
#[path = "attach/helpers.rs"]
mod helpers;
#[path = "attach/logging.rs"]
mod logging;
#[path = "attach/plugin_config.rs"]
mod plugin_config;
#[path = "attach/plugin_configuration.rs"]
mod plugin_configuration;
#[path = "attach/plugins.rs"]
mod plugins;
#[path = "attach/preflight.rs"]
mod preflight;
#[path = "attach/control/service.rs"]
mod service;
#[path = "attach/watched.rs"]
mod watched;
pub(crate) use watched::{HeldLlmRequest, WatchedTraces};

use collector_instance::CollectorInstance;
use config_core::capture_profile::{
    DeploymentPermissionAvailability, DeploymentPermissionPolicy, LaunchSeccompRequirements,
    PermissionMode, resolve_deployment_permissions,
};
use config_core::daemon::{
    DiagnosticLogLevel, FileObservationConfig, PayloadRedactionPolicy, PayloadStdioStorageMode,
    SemanticRetentionConfig,
};
use config_core::trace_snapshot::CaptureProfileSnapshot;
use control_contract::command::{
    DeploymentPermissionMode, ProcessRef, ResolveLaunchPermissionsCommand,
    ResolveLaunchTlsPlanCommand, TrackAddCommand,
};
use control_contract::reply::{
    ControlError, LaunchPermissionsReply, LaunchTlsPlanReply, PluginCommandReply, TrackAddReply,
};
use ebpf_collector::EbpfCollector;
use ebpf_collector::procfs::{ProcfsIdentityReader, ProcfsTreeSnapshotter};
use export_core::ExportRuntime;
use model_core::capability::Capability;
use model_core::diagnostics::{DiagnosticRecord, DiagnosticSeverity};
use model_core::ids::TraceId;
use model_core::process::{ProcessIdentity, ProcessObservation, ProcessRecord};
use plugin_system_contracts::PluginInstanceStatus;
use process_identity::{
    ProcessIdentityAccess, ProcessIdentityLookup, ProcessSelector, ProcessService,
    ProcessTargetObservationError, ProcessTargetResolver, ProcessTreeObservationError,
};
use provider_label::ProviderClassifier;
use recording_runtime::RecordingWriter;
use semantic_action_runtime::LiveSemanticActionRuntime;
use storage_core::StorageBackend;

use crate::profiles::DaemonProfileRegistry;
use crate::service_host::{AttachService, LaunchAttachmentStep};
use crate::services::alert_forwarding::AlertForwardingService;
use crate::services::alert_ingress::AlertIngress;
use crate::services::application_protocol::ApplicationProtocolAnalyzer;
use crate::services::command_control::CommandControlService;
use crate::services::control_runtime::ControlPluginRuntime;
use crate::services::enforcement::FileEnforcementService;
use crate::services::identity::ProcessErrorMapper;
use crate::services::network_control::NetworkControlService;
use crate::services::payload_gate::{PayloadBodyRetentionGate, SocketHttpPayloadGate};
use crate::services::post_trace::{PostTraceBroker, PostTraceCoordinator};
use crate::services::process_seccomp::{ProcessSeccompObservation, ProcessSeccompService};
use crate::services::resource_profiling::{ResourceProfilingAdapter, ScopePersistenceAdapter};
use crate::services::retention::StorageRetentionService;
use crate::services::seccomp_notify::SeccompNotifyService;
use crate::services::seccomp_socket::SeccompSocketService;
use crate::services::seccomp_tls::SeccompTlsService;
use crate::services::tls_sync::TlsSyncService;
use crate::services::workload_diagnostics::WorkloadDiagnostics;
pub(crate) type PendingLaunchAttachment =
    AttachmentOperation<crate::services::tls_sync::PendingTlsPreparation>;

use self::helpers::capability_requested;

pub(crate) struct StorageAttachService {
    pub(super) profiles: DaemonProfileRegistry,
    /// Host/VM id (OTel `host.id`) stamped onto every trace this daemon emits.
    pub(super) host_id: Option<String>,
    pub(super) launch_seccomp_requirements: LaunchSeccompRequirements,
    pub(super) storage: Box<dyn StorageBackend>,
    pub(super) storage_config: storage_contracts::StorageConfig,
    pub(super) processes:
        ProcessService<ProcfsIdentityReader, ProcfsTreeSnapshotter, storage_core::StorageError>,
    pub(super) collector: EbpfCollector,
    pub(super) lsm_access_control: Option<std::sync::Arc<access_control::lsm::LsmController>>,
    pub(super) lsm_boundary_alerts: crate::services::access_control::LsmBoundaryAlerts,
    pub(super) network_boundary_alerts: crate::services::network_control::NetworkBoundaryAlerts,
    pub(super) host_ebpf_preflight:
        BTreeMap<model_core::ids::ProfileName, preflight::EbpfPreflightReport>,
    pub(super) next_event_id: u64,
    pub(super) next_diagnostic_id: u64,
    pub(super) next_payload_segment_id: u64,
    pub(super) payload_tls_enabled: bool,
    pub(super) diagnostic_log_level: DiagnosticLogLevel,
    pub(super) last_payload_tls_diagnostics: Option<String>,
    pub(super) payload_tls_redaction_policy: PayloadRedactionPolicy,
    pub(super) payload_stdio_enabled: bool,
    pub(super) payload_stdio_redaction_policy: PayloadRedactionPolicy,
    pub(super) payload_stdio_stdin_storage_mode: PayloadStdioStorageMode,
    pub(super) payload_stdio_stdout_storage_mode: PayloadStdioStorageMode,
    pub(super) payload_stdio_stderr_storage_mode: PayloadStdioStorageMode,
    pub(super) payload_socket_enabled: bool,
    pub(super) payload_socket_redaction_policy: PayloadRedactionPolicy,
    pub(super) socket_payload_gate: SocketHttpPayloadGate,
    pub(super) payload_body_retention_gate: PayloadBodyRetentionGate,
    pub(super) payload_reorderer: crate::services::payload::reorder::PayloadSegmentReorderer,
    pub(super) seccomp_notify: SeccompNotifyService,
    pub(super) seccomp_tls: SeccompTlsService,
    pub(super) tls_sync: TlsSyncService,
    pub(super) seccomp_socket: SeccompSocketService,
    pub(super) process_seccomp: ProcessSeccompService,
    pub(super) command_control: CommandControlService,
    pub(super) network_control: NetworkControlService,
    pub(super) pending_process_seccomp_observations: Vec<ProcessSeccompObservation>,
    pub(super) semantic_retention: SemanticRetentionConfig,
    pub(super) file_observation: FileObservationConfig,
    pub(super) application_protocol: ApplicationProtocolAnalyzer,
    pub(super) resource_metrics: ResourceProfilingAdapter,
    pub(super) storage_retention: StorageRetentionService,
    pub(super) enforcement: FileEnforcementService,
    pub(super) control_plugins: ControlPluginRuntime,
    plugin_configs: plugin_config::PluginConfigManager,
    pub(super) semantic_actions: LiveSemanticActionRuntime,
    pub(super) recording: recording_runtime::RecordingRuntime,
    pub(super) export_runtime: ExportRuntime,
    pub(super) alert_ingress: AlertIngress,
    pub(super) idle_detection: idle_detector::IdleDetector,
    pub(super) fsm: Option<std::sync::Arc<crate::services::fsm::FsmService>>,
    pub(super) agent_executions: agent_host::ExecutionStates,
    pub(super) idle_detection_alert_host: Option<std::sync::Arc<dyn plugin_system::AlertHost>>,
    pub(super) alert_forwarding: AlertForwardingService,
    pub(super) post_trace_broker: PostTraceBroker,
    pub(super) post_trace_coordinator: PostTraceCoordinator,
    pub(super) workload_diagnostics: WorkloadDiagnostics,
    pub(super) finalized_terminal_traces: BTreeSet<model_core::ids::TraceId>,
    /// Reaped launch roots awaiting their queued process events.
    pub(super) pending_launch_exits: BTreeMap<model_core::ids::TraceId, (Instant, SystemTime)>,
    pub(super) pending_terminal_finalizations: BTreeSet<model_core::ids::TraceId>,
    pub(super) terminal_finalization_queued_at: BTreeMap<model_core::ids::TraceId, Instant>,
    /// Launchers waiting for their trace to settle before they exit.
    pub(super) exit_settles: crate::services::live::exit_settle::ExitSettles,
    pub(super) finalization_traces_per_cycle: usize,
    pub(super) finalization_poll_interval: Duration,
    pub(super) terminal_settle_delay: Duration,
    pub(super) finalization_shutdown_drain_timeout: Duration,
    pub(super) shutdown_runtime_timeout: Duration,
    pub(super) diagnosed_terminal_open_memberships:
        BTreeSet<(model_core::ids::TraceId, ProcessIdentity)>,
    pub(super) provider_classifier: Box<dyn ProviderClassifier>,
    pub(super) provider_classification_enabled: bool,
    /// Cross-batch tool name cache: trace_id → (llm_call_action_id → tool_name).
    /// Populated when LlmResponse actions arrive; consumed by propagate_tool_names_to_commands
    /// to retroactively set command.tool.name on CommandInvocations that were persisted
    /// before their corresponding LlmResponse was processed.
    pub(super) pending_tool_names: BTreeMap<TraceId, BTreeMap<String, String>>,
    pub(super) watched: watched::WatchedTraces,
}
impl StorageAttachService {
    fn resolve_process_ref(
        &self,
        process: &ProcessRef,
    ) -> Result<ProcessObservation, ControlError> {
        self.processes
            .resolve_target(&ProcessSelector {
                namespace_pid: process.namespace_pid,
                pid_namespace: process.pid_namespace.clone(),
            })
            .map_err(|error| ControlError::new("pid_resolution", error.to_string()))
    }

    pub(super) fn resolve_process_observation(
        &mut self,
        observation: ProcessObservation,
    ) -> Result<(ProcessIdentity, Option<ProcessRecord>), ControlError> {
        let resolution = self
            .processes
            .register_observation(observation)
            .map_err(|error| {
                ProcessErrorMapper::registration_error(
                    error,
                    "process_identity_resolution",
                    "process_id_block_install",
                )
            })?;
        let changed = resolution.created || resolution.enriched;
        let record = changed
            .then(|| self.processes.record(resolution.identity).cloned())
            .flatten();
        Ok((resolution.identity, record))
    }

    pub(crate) fn collector_name(&self) -> String {
        self.collector.descriptor().name.to_string()
    }

    pub(crate) fn collector_ready(&self) -> bool {
        self.collector.probe_result().reason_unavailable.is_none()
    }

    pub(crate) fn any_host_ebpf_preflight_available(&self) -> bool {
        self.host_ebpf_preflight
            .values()
            .any(|report| report.available)
    }

    pub(crate) fn collector_descriptor(&self) -> collector_capability::CollectorDescriptor {
        self.collector.descriptor().clone()
    }

    pub(crate) fn set_id_seeds(&mut self, next_event_id: u64, next_diagnostic_id: u64) {
        self.next_event_id = next_event_id;
        self.next_diagnostic_id = next_diagnostic_id;
    }

    pub(crate) fn set_payload_segment_id_seed(&mut self, next_payload_segment_id: u64) {
        self.next_payload_segment_id = next_payload_segment_id;
    }
}
