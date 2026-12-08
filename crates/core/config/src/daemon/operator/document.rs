//! Hierarchical operator config document.

use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use model_core::capability::{Capability, CapabilityRequest, RequestMode};
use model_core::ids::ProfileName;
use serde::{Deserialize, Serialize};
use storage_contracts::{
    EventRecordLayout, SQLITE_MAX_EVENT_RECORD_BLOCK_EVENTS,
    SQLITE_MAX_EVENT_RECORD_BLOCK_UNCOMPRESSED_BYTES, StorageConfig,
};

use super::super::{
    AccessControlConfig, AgentInvocationConfig, ApplicationProtocolConfig, ClusterCenterConfig,
    ClusterConfig, ClusterReportConfig, CommandControlConfig, CommandControlGrayConfig,
    DEFAULT_ACTIVE_TRACE_MAX, DEFAULT_CONTROL_ACCEPT_RETRY_DELAY_MS,
    DEFAULT_CONTROL_PENDING_CONNECTION_MAX, DEFAULT_FINALIZATION_POLL_INTERVAL_MS,
    DEFAULT_FINALIZATION_SETTLE_DELAY_MS, DEFAULT_FINALIZATION_SHUTDOWN_DRAIN_TIMEOUT_MS,
    DEFAULT_FINALIZATION_TRACES_PER_CYCLE, DEFAULT_LLM_PROJECTION_MAX_ACTION_VERSIONS_PER_TRACE,
    DEFAULT_LLM_PROJECTION_MAX_PENDING_TRAJECTORY_ACTIONS_PER_TRACE,
    DEFAULT_LLM_PROJECTION_MAX_TOOL_ENTRIES_PER_TRACE, DEFAULT_LLM_REQUEST_BODY_EXPORT_MAX_BYTES,
    DEFAULT_LLM_TOOL_RESULT_EXPORT_MAX_BYTES, DEFAULT_PLUGIN_ALERT_DRAIN_TIMEOUT_MS,
    DEFAULT_PLUGIN_ALERT_QUEUE_CAPACITY, DEFAULT_PLUGIN_ALERT_WRITES_PER_CYCLE,
    DEFAULT_PLUGIN_DISCOVERY_DIRECTORIES, DEFAULT_PLUGIN_DISCOVERY_MANIFEST_MAX_BYTES,
    DEFAULT_PLUGIN_DISCOVERY_MAX_PACKAGES, DEFAULT_POST_TRACE_ADMISSION_TIMEOUT_MS,
    DEFAULT_POST_TRACE_BROKER_QUEUE_CAPACITY, DEFAULT_POST_TRACE_BROKER_REPLY_TIMEOUT_MS,
    DEFAULT_POST_TRACE_EXECUTION_TIMEOUT_MS, DEFAULT_POST_TRACE_MAX_IN_FLIGHT_TASKS,
    DEFAULT_POST_TRACE_REQUESTS_PER_CYCLE, DEFAULT_POST_TRACE_SHUTDOWN_DRAIN_TIMEOUT_MS,
    DEFAULT_TLS_DYNAMIC_EXEC_PLAN_TIMEOUT_MS, DEFAULT_WEB_ALERTS_LIMIT,
    DEFAULT_WEB_ALERTS_MAX_LIMIT, DisabledOrPath, EbpfCollectorConfig, EbpfEnabledMode,
    EnforcementBuiltinRuleConfig, EnforcementConfig, EnforcementMarkStrategy, EnforcementScope,
    FileBulkReadObservationConfig, FileCollectionConfig, FileIoCollectionConfig,
    FileIoSummaryConfig, FileMetadataRetention, FileObservationConfig, FileRawEventRetention,
    FileTtyObservationConfig, FsEnumerateObservationConfig, Http1ProtocolConfig,
    Http2DataContentRetention, Http2ProtocolConfig, HttpBodyRetention, HttpExchangeConfig,
    HttpHeadersRetention, IpcLineageConfig, L0LlmCallRetention, L0McpCallRetention, L1SseRetention,
    L2HttpRetention, L2WebSocketRetention, L3Http2FrameRetention, L4PayloadRetention,
    LlmAssemblyConfig, LlmProjectionStateConfig, LlmRequestBodyExportRetention,
    LlmRequestContentRetention, LlmResponseContentRetention, LlmStreamClassifierConfig,
    LlmToolCallRetention, LlmToolResultContentExportRetention, LlmTrajectoryConfig,
    LlmUsageRetention, LlmWebSocketConfig, McpJsonRpcContentRetention, MemlockRlimit,
    NetworkControlConfig, NetworkControlSeccompSyscall, PayloadBodyContentRetention, PayloadConfig,
    PayloadMcpConfig, PayloadRedactionPolicy, PayloadSocketCaptureBackend, PayloadSocketConfig,
    PayloadSocketSeccompSyscall, PayloadStdioConfig, PayloadStdioStorageMode,
    PayloadTlsCaptureBackend, PayloadTlsConfig, PayloadTlsLibrary, PayloadTlsLibraryPath,
    PayloadTlsResolver, PayloadTlsSeccompSyscall, PayloadTlsSource,
    PayloadTlsSyncRuntimeLibraryPath, PluginAlertRuntimeConfig, PluginDiscoveryConfig,
    PostTraceRuntimeConfig, ProcessSeccompConfig, ProcessSeccompSyscall, SeccompNotifyConfig,
    SemanticContentOwner, SemanticRetentionConfig, SocketPermissions, SseDataPolicy,
    SseEventContentRetention, StartupPluginFailurePolicy, StartupPluginLoadConfig,
    StartupPluginsConfig, StorageRetentionConfig, TraceFinalizationConfig, WebAlertsConfig,
    WebCheckpointsConfig, WebServerConfig, WorkloadDiagnosticsConfig,
};
use super::{
    OperatorConfig, validate_application_protocol_config, validate_enforcement_config,
    validate_ipc_lineage_config, validate_seccomp_config,
};
use crate::capture_profile::CaptureProfile;
use crate::export::ExportConfig;
use crate::framework::{ConfigError, ConfigModel};
use crate::provider_rules::ProviderRuleSetConfig;

#[path = "document/alert_forwarding/mod.rs"]
mod alert_forwarding;
#[path = "document/app.rs"]
mod app;
#[path = "document/base/document.rs"]
mod base;
#[path = "document/behavior_analysis.rs"]
mod behavior_analysis;
#[path = "document/checkpoint.rs"]
mod checkpoint;
#[path = "document/cluster.rs"]
mod cluster;
#[path = "document/command.rs"]
mod command;
#[path = "document/file.rs"]
mod file;
#[path = "document/hand_observation/mod.rs"]
mod hand_observation;
#[path = "document/helpers.rs"]
mod helpers;
#[path = "document/idle_detection.rs"]
mod idle_detection;
#[path = "document/network.rs"]
mod network;
#[path = "document/payload.rs"]
mod payload;
#[path = "document/plugin/mod.rs"]
mod plugin;
#[path = "document/process.rs"]
mod process;
#[path = "document/sandbox_alerts/mod.rs"]
mod sandbox_alerts;
#[path = "document/sandbox_evidence/mod.rs"]
mod sandbox_evidence;
#[path = "document/semantic.rs"]
mod semantic;

use alert_forwarding::*;
use app::*;
use base::*;
use behavior_analysis::*;
use checkpoint::*;
use cluster::*;
use command::*;
use file::*;
use hand_observation::*;
use helpers::*;
use idle_detection::*;
use network::*;
use payload::*;
use plugin::*;
use process::*;
use sandbox_alerts::*;
use sandbox_evidence::*;
use semantic::*;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct OperatorDocument {
    control: ControlDocument,
    storage: StorageDocument,
    web: WebDocument,
    cluster: ClusterDocument,
    export: ExportDocument,
    plugins: PluginsDocument,
    alert_forwarding: AlertForwardingDocument,
    hand_observation: HandObservationDocument,
    sandbox_evidence: SandboxEvidenceDocument,
    sandbox_alerts: SandboxAlertsDocument,
    capture: CaptureDocument,
    ebpf: EbpfDocument,
    payload: PayloadDocument,
    seccomp_notify: SeccompNotifyDocument,
    process_seccomp: ProcessSeccompDocument,
    agent_invocation: AgentInvocationDocument,
    semantic_retention: SemanticRetentionDocument,
    idle_detection: IdleDetectionDocument,
    #[serde(alias = "fsm")]
    behavior_analysis: BehaviorAnalysisDocument,
    file_observation: FileObservationDocument,
    application: ApplicationDocument,
    resource_profiling: toml::Table,
    provider: ProviderDocument,
    checkpoint: CheckpointDocument,
    access_control: AccessControlConfig,
    enforcement: EnforcementDocument,
    command_control: CommandControlDocument,
    network_control: NetworkControlDocument,
    supervision: SupervisionDocument,
}

impl Default for OperatorDocument {
    fn default() -> Self {
        Self {
            control: ControlDocument::default(),
            storage: StorageDocument::default(),
            web: WebDocument::default(),
            cluster: ClusterDocument::default(),
            export: ExportDocument::default(),
            plugins: PluginsDocument::default(),
            alert_forwarding: AlertForwardingDocument::default(),
            hand_observation: HandObservationDocument::default(),
            sandbox_evidence: SandboxEvidenceDocument::default(),
            sandbox_alerts: SandboxAlertsDocument::default(),
            capture: CaptureDocument::default(),
            ebpf: EbpfDocument::default(),
            payload: PayloadDocument::default(),
            seccomp_notify: SeccompNotifyDocument::default(),
            process_seccomp: ProcessSeccompDocument::default(),
            agent_invocation: AgentInvocationDocument::default(),
            semantic_retention: SemanticRetentionDocument::default(),
            idle_detection: IdleDetectionDocument::default(),
            behavior_analysis: BehaviorAnalysisDocument::default(),
            file_observation: FileObservationDocument::default(),
            application: ApplicationDocument::default(),
            resource_profiling: toml::Table::new(),
            provider: ProviderDocument::default(),
            checkpoint: CheckpointDocument::default(),
            access_control: AccessControlConfig::default(),
            enforcement: EnforcementDocument::default(),
            command_control: CommandControlDocument::default(),
            network_control: NetworkControlDocument::default(),
            supervision: SupervisionDocument::default(),
        }
    }
}

impl ConfigModel for OperatorDocument {
    const MODEL_NAME: &'static str = "operator";

    fn validate(&self) -> Result<(), ConfigError> {
        let profiling =
            resource_profiling::ResourceProfilingConfig::parse(&self.resource_profiling)
                .map_err(ConfigError::new)?;
        if !profiling.workload_enabled()
            && self
                .capture
                .capabilities
                .iter()
                .any(|capability| capability == "resource-metrics")
        {
            return Err(ConfigError::new(
                "capture requires resource-metrics while resource_profiling.collection.workload is disabled",
            ));
        }
        if self.capture.capabilities.is_empty() {
            return Err(ConfigError::new("capture.capabilities must not be empty"));
        }
        self.behavior_analysis
            .to_config()
            .map_err(ConfigError::new)?;
        Ok(())
    }
}

impl OperatorDocument {
    pub(super) fn parse(raw: &str) -> Result<Self, String> {
        Self::from_toml(raw).map_err(|error| error.to_string())
    }

    pub(super) fn default_toml() -> Result<String, String> {
        let mut document = Self::default();
        document.resource_profiling =
            resource_profiling::ResourceProfilingConfig::default_document()?;
        document.to_toml().map_err(|error| error.to_string())
    }

    pub(super) fn from_config(config: &OperatorConfig) -> Self {
        let mut required = Vec::new();
        let mut opportunistic = Vec::new();
        let mut disabled = Vec::new();
        for request in &config.capture_profile.capabilities {
            let target = match request.mode {
                RequestMode::Required => &mut required,
                RequestMode::Opportunistic => &mut opportunistic,
                RequestMode::Disabled => &mut disabled,
            };
            target.push(capability_as_str(&request.capability).to_string());
        }
        let storage = StorageDocument {
            backend: config.storage.backend().as_str().to_string(),
            sqlite: config
                .storage
                .sqlite_config()
                .map(|sqlite| SqliteStorageDocument {
                    path: sqlite.path.display().to_string(),
                    busy_timeout_ms: sqlite.busy_timeout_ms,
                    cold_field_compression_min_bytes: sqlite.cold_field_compression_min_bytes,
                    cold_field_zstd_level: sqlite.cold_field_zstd_level,
                    event_payload_dictionary_cache_bytes: sqlite
                        .event_payload_dictionary_cache_bytes,
                    event_path_dictionary_cache_bytes: sqlite.event_path_dictionary_cache_bytes,
                    event_record_layout: sqlite.event_record_layout.as_str().to_string(),
                    event_record_block_max_events: sqlite.event_record_block_max_events,
                    event_record_block_max_uncompressed_bytes: sqlite
                        .event_record_block_max_uncompressed_bytes,
                    event_record_block_zstd_level: sqlite.event_record_block_zstd_level,
                }),
            retention: StorageRetentionDocument::from_config(&config.storage_retention),
        };
        Self {
            control: ControlDocument {
                socket_path: config.socket_path.display().to_string(),
                socket_mode_octal: format!("{:o}", config.socket_permissions.mode),
                pending_connection_max: config.control_pending_connection_max,
                accept_retry_delay_ms: config.control_accept_retry_delay_ms,
                active_trace_max: config.active_trace_max,
                pid_file: config.pid_file.display().to_string(),
                log_path: config.log_path.display().to_string(),
                diagnostic_log_level: diagnostic_log_level_as_str(config.diagnostic_log_level)
                    .to_string(),
                host_id: config.host_id.clone(),
                workload_diagnostics: WorkloadDiagnosticsDocument {
                    enabled: config.workload_diagnostics.enabled,
                    interval_ms: config.workload_diagnostics.interval_ms,
                },
                finalization: FinalizationDocument {
                    traces_per_cycle: config.trace_finalization.traces_per_cycle,
                    poll_interval_ms: config.trace_finalization.poll_interval_ms,
                    settle_delay_ms: config.trace_finalization.settle_delay_ms,
                    shutdown_drain_timeout_ms: config.trace_finalization.shutdown_drain_timeout_ms,
                    post_trace: PostTraceDocument {
                        max_in_flight_tasks: config
                            .trace_finalization
                            .post_trace
                            .max_in_flight_tasks,
                        broker_queue_capacity: config
                            .trace_finalization
                            .post_trace
                            .broker_queue_capacity,
                        requests_per_cycle: config.trace_finalization.post_trace.requests_per_cycle,
                        broker_reply_timeout_ms: config
                            .trace_finalization
                            .post_trace
                            .broker_reply_timeout_ms,
                        admission_timeout_ms: config
                            .trace_finalization
                            .post_trace
                            .admission_timeout_ms,
                        execution_timeout_ms: config
                            .trace_finalization
                            .post_trace
                            .execution_timeout_ms,
                        shutdown_drain_timeout_ms: config
                            .trace_finalization
                            .post_trace
                            .shutdown_drain_timeout_ms,
                    },
                },
            },
            storage,
            web: WebDocument {
                listen_addr: config.web.listen_addr.to_string(),
                request_read_timeout_ms: config
                    .web
                    .request_read_timeout
                    .map(|duration| duration.as_millis().to_string())
                    .unwrap_or_else(|| "disabled".to_string()),
                alerts: WebAlertsDocument {
                    default_limit: config.web.alerts.default_limit,
                    max_limit: config.web.alerts.max_limit,
                },
                checkpoints: config.web.checkpoints,
            },
            cluster: ClusterDocument::from_config(&config.cluster),
            export: ExportDocument {
                snapshot: SnapshotExportDocument {
                    graph_schema_version: config.export_config.graph_schema_version.clone(),
                    allow_active_trace_snapshot: config.export_config.allow_active_trace_snapshot,
                    directory: config.export_config.output_directory.display().to_string(),
                    payload_bytes_enabled: config.export_config.payload_bytes_enabled,
                    payload_text_enabled: config.export_config.payload_text_enabled,
                },
            },
            plugins: PluginsDocument::from_config(
                &config.plugin_discovery,
                &config.plugin_alert_runtime,
                &config.startup_plugins,
            ),
            alert_forwarding: AlertForwardingDocument::from_config(&config.alert_forwarding),
            hand_observation: HandObservationDocument::from_config(&config.hand_observation),
            sandbox_evidence: SandboxEvidenceDocument::from_config(&config.sandbox_evidence),
            sandbox_alerts: SandboxAlertsDocument::from_config(&config.sandbox_alerts),
            capture: CaptureDocument {
                profile_name: config.capture_profile.name.as_str().to_string(),
                agent_descendant_observation_depth: config
                    .capture_profile
                    .agent_descendant_observation_depth,
                capabilities: required,
                opportunistic_capabilities: opportunistic,
                disabled_capabilities: disabled,
            },
            ebpf: EbpfDocument {
                enabled: config.ebpf_config.enabled_mode.to_string(),
                memlock_rlimit: memlock_rlimit_as_str(config.ebpf_config.memlock_rlimit),
                tracked_process_max_entries: config.ebpf_config.tracked_process_max_entries,
                pending_operation_max_entries: config.ebpf_config.pending_operation_max_entries,
                fd_per_process_max_entries: config.ebpf_config.fd_per_process_max_entries,
                suppressed_fd_max_entries: config.ebpf_config.suppressed_fd_max_entries,
                suppressed_fd_index_slots_per_process: config
                    .ebpf_config
                    .suppressed_fd_index_slots_per_process,
                event_ring_buffer_max_bytes: config.ebpf_config.event_ring_buffer_max_bytes,
                diagnostics_summary_interval_ms: config.ebpf_config.diagnostics_summary_interval_ms,
                file_path_capture_enabled: config.ebpf_config.file_path_capture_enabled,
                file_path_max_bytes: config.ebpf_config.file_path_max_bytes,
                net_send_recv_aggregation: config.ebpf_config.net_send_recv_aggregation,
                ipc_lineage: IpcLineageDocument::from_config(&config.ebpf_config.ipc_lineage),
            },
            payload: PayloadDocument::from_config(&config.payload_config),
            seccomp_notify: SeccompNotifyDocument {
                enabled: config.seccomp_notify.enabled,
                reserved_listener_fd: config.seccomp_notify.reserved_listener_fd,
            },
            process_seccomp: ProcessSeccompDocument {
                enabled: config.process_seccomp.enabled,
                syscalls: config
                    .process_seccomp
                    .syscalls
                    .iter()
                    .map(process_seccomp_syscall_as_str)
                    .map(str::to_string)
                    .collect(),
                max_args: config.process_seccomp.max_args,
                max_arg_bytes: config.process_seccomp.max_arg_bytes,
                max_total_arg_bytes: config.process_seccomp.max_total_arg_bytes,
                pending_max_entries: config.process_seccomp.pending_max_entries,
            },
            agent_invocation: AgentInvocationDocument {
                enabled: config.agent_invocation.enabled,
                commands: config.agent_invocation.commands.clone(),
                tool_names: config.agent_invocation.tool_names.clone(),
            },
            semantic_retention: SemanticRetentionDocument::from_config(&config.semantic_retention),
            file_observation: FileObservationDocument::from_config(&config.file_observation),
            application: ApplicationDocument::from_config(&config.application_protocol),
            resource_profiling: config.resource_profiling.clone(),
            provider: ProviderDocument {
                rules_enabled: config.provider_rule_set.is_some(),
                rules_path: config
                    .provider_rule_set
                    .as_ref()
                    .map(|provider| provider.rules_path.display().to_string())
                    .unwrap_or_else(|| ProviderDocument::default().rules_path),
                unknown_provider_label: config
                    .provider_rule_set
                    .as_ref()
                    .map(|provider| provider.unknown_provider_label.clone())
                    .unwrap_or_else(|| ProviderDocument::default().unknown_provider_label),
            },
            checkpoint: CheckpointDocument::from_config(
                config.checkpoint_catalog_path.as_deref(),
                &config.checkpoint_backends,
                config.checkpoint_runtime,
            ),
            access_control: config.access_control.clone(),
            enforcement: EnforcementDocument {
                enabled: config.enforcement.enabled,
                scope: enforcement_scope_as_str(config.enforcement.scope).to_string(),
                rules_path: config.enforcement.rules_path.display().to_string(),
                builtin_rules: config
                    .enforcement
                    .builtin_rules
                    .iter()
                    .map(EnforcementBuiltinRuleDocument::from_config)
                    .collect(),
                default_decision: config.enforcement.default_decision.as_str().to_string(),
                mark_strategy: enforcement_mark_strategy_as_str(config.enforcement.mark_strategy)
                    .to_string(),
                audit_enabled: config.enforcement.audit_enabled,
                event_buffer_bytes: config.enforcement.event_buffer_bytes,
                seccomp_path_max_bytes: config.enforcement.seccomp_path_max_bytes,
            },
            command_control: CommandControlDocument {
                enabled: config.command_control.enabled,
                rules_path: config.command_control.rules_path.display().to_string(),
                default_decision: config.command_control.default_decision.as_str().to_string(),
                failure_decision: config.command_control.failure_decision.as_str().to_string(),
                audit_enabled: config.command_control.audit_enabled,
                audit_default_allow: config.command_control.audit_default_allow,
                path_max_bytes: config.command_control.path_max_bytes,
                argv_max_count: config.command_control.argv_max_count,
                argv_max_arg_bytes: config.command_control.argv_max_arg_bytes,
                argv_max_total_bytes: config.command_control.argv_max_total_bytes,
                pending_decision_max: config.command_control.pending_decision_max,
                reusable_cache_max_entries: config.command_control.reusable_cache_max_entries,
                gray: CommandControlGrayDocument {
                    timeout_ms: config.command_control.gray.timeout_ms,
                    concurrency_limit: config.command_control.gray.concurrency_limit,
                    fallback: config.command_control.gray.fallback.as_str().to_string(),
                },
            },
            network_control: NetworkControlDocument {
                enabled: config.network_control.enabled,
                rules_path: config.network_control.rules_path.display().to_string(),
                syscalls: config
                    .network_control
                    .syscalls
                    .iter()
                    .copied()
                    .map(network_control_seccomp_syscall_as_str)
                    .map(str::to_string)
                    .collect(),
                default_decision: config.network_control.default_decision.as_str().to_string(),
                failure_decision: config.network_control.failure_decision.as_str().to_string(),
                audit_enabled: config.network_control.audit_enabled,
                audit_default_allow: config.network_control.audit_default_allow,
                pending_decision_max: config.network_control.pending_decision_max,
                reusable_cache_max_entries: config.network_control.reusable_cache_max_entries,
                alert_window_ms: config.network_control.alert_window_ms,
                alert_max_groups: config.network_control.alert_max_groups,
            },
            supervision: SupervisionDocument {
                startup_wait_ms: config.startup_wait_ms,
                shutdown_wait_ms: config.shutdown_wait_ms,
                poll_interval_ms: config.supervision_poll_interval_ms,
            },
            idle_detection: IdleDetectionDocument::from_config(&config.idle_detection),
            behavior_analysis: BehaviorAnalysisDocument::from_config(&config.fsm),
        }
    }

    pub(super) fn to_config(&self) -> Result<OperatorConfig, String> {
        if !self.semantic_retention.projection_enabled
            && self.capture.agent_descendant_observation_depth()? != -1
        {
            return Err(
                "semantic_retention.projection_enabled=false requires capture.agent_descendant_observation_depth=-1 because agent depth depends on semantic agent identification"
                    .to_string(),
            );
        }
        let capabilities = self.capture.capability_requests()?;
        if capabilities.is_empty() {
            return Err("at least one capability is required".to_string());
        }
        let payload_config = PayloadConfig {
            tls: self.payload.tls.to_config()?,
            stdio: self.payload.stdio.to_config()?,
            socket: self.payload.socket.to_config()?,
            mcp: self.payload.mcp.to_config()?,
        };
        let ebpf_config = self.ebpf.to_config()?;
        validate_ipc_lineage_config(
            &ebpf_config.ipc_lineage,
            &capabilities,
            &payload_config,
            self.semantic_retention.projection_enabled,
        )?;
        let seccomp_notify = self.seccomp_notify.to_config();
        let process_seccomp = self.process_seccomp.to_config()?;
        let application_protocol = self.application.to_config()?;
        validate_application_protocol_config(
            &application_protocol,
            payload_config.tls.enabled,
            payload_config.socket.enabled,
            &capabilities,
        )?;
        let enforcement = self.enforcement.to_config()?;
        validate_enforcement_config(&enforcement, &capabilities)?;
        let command_control = self.command_control.to_config()?;
        let network_control = self.network_control.to_config()?;
        let access_control = self.access_control.resolve(
            enforcement.enabled,
            command_control.enabled,
            network_control.enabled,
        );
        access_control.validate(&capabilities)?;
        if access_control.uses_lsm() && ebpf_config.enabled_mode == EbpfEnabledMode::False {
            return Err(
                "LSM access control requires host eBPF enabled for kernel identity binding".into(),
            );
        }
        validate_seccomp_config(
            &access_control,
            &seccomp_notify,
            &payload_config.tls,
            &payload_config.socket,
            &process_seccomp,
            &enforcement,
            &command_control,
            &network_control,
            &capabilities,
        )?;
        let (plugin_discovery, plugin_alert_runtime, startup_plugins) = self.plugins.to_config()?;
        let alert_forwarding = self.alert_forwarding.to_config()?;
        let hand_observation = self.hand_observation.to_config()?;
        let sandbox_evidence = self.sandbox_evidence.to_config()?;
        let sandbox_alerts = self.sandbox_alerts.to_config()?;
        let trace_finalization = self.control.finalization.to_config()?;
        let shutdown_wait_ms = require_positive_u64(
            "supervision.shutdown_wait_ms",
            self.supervision.shutdown_wait_ms,
        )?;
        let supervision_poll_interval_ms = require_positive_u64(
            "supervision.poll_interval_ms",
            self.supervision.poll_interval_ms,
        )?;
        let minimum_shutdown_wait_ms = trace_finalization
            .shutdown_drain_timeout_ms
            .checked_add(trace_finalization.shutdown_drain_timeout_ms)
            .and_then(|total| total.checked_add(trace_finalization.shutdown_drain_timeout_ms))
            .and_then(|total| {
                total.checked_add(trace_finalization.post_trace.shutdown_drain_timeout_ms)
            })
            .and_then(|total| total.checked_add(plugin_alert_runtime.drain_timeout_ms))
            .and_then(|total| total.checked_add(supervision_poll_interval_ms))
            .ok_or_else(|| {
                "configured shutdown drain budgets overflow u64 milliseconds".to_string()
            })?;
        let minimum_shutdown_wait_ms = if hand_observation.enabled {
            minimum_shutdown_wait_ms
                .checked_add(sandbox_evidence.shutdown_drain_timeout_ms)
                .ok_or_else(|| {
                    "configured Hand observation shutdown budget overflows u64 milliseconds"
                        .to_string()
                })?
        } else {
            minimum_shutdown_wait_ms
        };
        let minimum_shutdown_wait_ms = if sandbox_alerts.enabled {
            minimum_shutdown_wait_ms
                .checked_add(sandbox_alerts.shutdown_drain_timeout_ms)
                .ok_or_else(|| {
                    "configured Sandbox alert shutdown budget overflows u64 milliseconds"
                        .to_string()
                })?
        } else {
            minimum_shutdown_wait_ms
        };
        let checkpoint_runtime = self.checkpoint.runtime()?;
        let minimum_shutdown_wait_ms = if self.checkpoint.enabled() {
            minimum_shutdown_wait_ms
                .checked_add(checkpoint_runtime.shutdown_drain_timeout_ms)
                .ok_or_else(|| {
                    "configured checkpoint shutdown budget overflows u64 milliseconds".to_string()
                })?
        } else {
            minimum_shutdown_wait_ms
        };
        if shutdown_wait_ms < minimum_shutdown_wait_ms {
            return Err(format!(
                "supervision.shutdown_wait_ms must be at least {minimum_shutdown_wait_ms}ms: 3 * control.finalization.shutdown_drain_timeout_ms (terminal + unsettled semantics + export) + control.finalization.post_trace.shutdown_drain_timeout_ms + plugins.alerts.drain_timeout_ms + supervision.poll_interval_ms, plus sandbox_evidence.shutdown_drain_timeout_ms when Hand observation is enabled, sandbox_alerts.shutdown_drain_timeout_ms when Sandbox alert storage is enabled and checkpoint.runtime.shutdown_drain_timeout_ms when checkpoint is enabled"
            ));
        }
        // Automatic checkpoints run at the LLM requests the semantic projection recognizes.
        if self.checkpoint.enabled()
            && !(self.semantic_retention.projection_enabled
                && self.semantic_retention.l0_llm_call.enabled)
        {
            return Err("checkpoint.enabled requires semantic_retention.projection_enabled and semantic_retention.l0_llm_call.enabled".to_string());
        }
        Ok(OperatorConfig {
            socket_path: PathBuf::from(&self.control.socket_path),
            socket_permissions: SocketPermissions {
                mode: parse_socket_mode(
                    "control.socket_mode_octal",
                    &self.control.socket_mode_octal,
                )?,
            },
            control_pending_connection_max: require_positive_u32(
                "control.pending_connection_max",
                self.control.pending_connection_max,
            )?,
            control_accept_retry_delay_ms: require_positive_u32(
                "control.accept_retry_delay_ms",
                self.control.accept_retry_delay_ms,
            )?,
            active_trace_max: require_positive_u32(
                "control.active_trace_max",
                self.control.active_trace_max,
            )?,
            pid_file: PathBuf::from(&self.control.pid_file),
            host_id: self
                .control
                .host_id
                .as_ref()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty()),
            storage: self.storage.to_config()?,
            storage_retention: self.storage.retention.to_config()?,
            web: self.web.to_config()?,
            cluster: self.cluster.to_config()?,
            export_config: self.export.snapshot.to_config(),
            plugin_discovery,
            plugin_alert_runtime,
            alert_forwarding,
            startup_plugins,
            hand_observation,
            sandbox_evidence,
            sandbox_alerts,
            log_path: PathBuf::from(&self.control.log_path),
            diagnostic_log_level: parse_value(
                "control.diagnostic_log_level",
                &self.control.diagnostic_log_level,
            )?,
            workload_diagnostics: self.control.workload_diagnostics.to_config()?,
            capture_profile: CaptureProfile::new(
                ProfileName::new(self.capture.profile_name.clone()),
                capabilities,
            )
            .with_agent_descendant_observation_depth(
                self.capture.agent_descendant_observation_depth()?,
            ),
            ebpf_config,
            payload_config,
            seccomp_notify,
            process_seccomp,
            agent_invocation: self.agent_invocation.to_config(),
            semantic_retention: self.semantic_retention.to_config()?,
            idle_detection: self.idle_detection.to_config()?,
            fsm: self.behavior_analysis.to_config()?,
            file_observation: self.file_observation.to_config()?,
            application_protocol,
            resource_profiling: self.resource_profiling.clone(),
            trace_finalization,
            provider_rule_set: self.provider.to_config(),
            checkpoint_catalog_path: self.checkpoint.to_config()?,
            checkpoint_backends: self.checkpoint.backends()?,
            checkpoint_runtime,
            access_control: self.access_control.clone(),
            enforcement,
            command_control,
            network_control,
            startup_wait_ms: require_positive_u64(
                "supervision.startup_wait_ms",
                self.supervision.startup_wait_ms,
            )?,
            shutdown_wait_ms,
            supervision_poll_interval_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn behavior_analysis_section_is_default_off_and_accepts_fsm_alias() {
        let baseline = OperatorDocument::default_toml().unwrap();
        assert!(baseline.contains("[behavior_analysis]"));
        let with_alias = baseline.replace("[behavior_analysis]", "[fsm]");
        let document = OperatorDocument::parse(&with_alias).unwrap();
        let config = document.to_config().unwrap();
        assert!(!config.fsm.enabled);
    }
}
