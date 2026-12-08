//! Construction of daemon runtime wiring from concrete adapters.

use collector_capability::CollectorDescriptor;
use config_core::daemon::{
    AccessControlConfig, AgentInvocationConfig, AlertForwardingConfig, ApplicationProtocolConfig,
    CommandControlConfig, DiagnosticLogLevel, EbpfCollectorConfig, EnforcementConfig,
    FileObservationConfig, FsmConfig, IdleDetectionConfig, NetworkControlConfig, PayloadConfig,
    PluginAlertRuntimeConfig, ProcessSeccompConfig, SeccompNotifyConfig, SemanticRetentionConfig,
    StorageRetentionConfig, TraceFinalizationConfig,
};
use config_core::provider_rules::ProviderRuleSetConfig;
use control_contract::reply::ControlError;
use export_core::ExportRuntime;
use model_core::capability::{Capability, CapabilityDescriptor, CapabilityField, GuaranteeClass};
use model_core::ids::CollectorName;
use provider_label::ProviderClassifier;
use rule_set_provider::classifier::RuleSetClassifier;
use rule_set_provider::config::RuleSetAdapterConfig;
use rule_set_provider::loader::load_rules;
use storage_contracts::StorageConfig;
use storage_core::StorageOpenMode;
use storage_factory::open_storage_backend;

use crate::profiles::DaemonProfileRegistry;
use crate::runtime_wiring::DaemonRuntimeWiring;

use super::alert_forwarding::AlertForwardingService;
use super::application_protocol::COLLECTOR_NAME as APPLICATION_PROTOCOL_COLLECTOR_NAME;
use super::attach::StorageAttachService;
use super::enforcement::{
    COLLECTOR_NAME as ENFORCEMENT_COLLECTOR_NAME, FileEnforcementService, enforcement_descriptor,
};
use super::network_control::NetworkControlService;
use super::process_seccomp::PROCESS_SECCOMP_COLLECTOR_NAME;
use super::resource_profiling::{
    COLLECTOR_NAME as RESOURCE_METRICS_COLLECTOR_NAME, ResourceProfilingAdapter,
};
use super::workload_diagnostics::WorkloadDiagnostics;

const TLS_SYNC_COLLECTOR_NAME: &str = "tls-sync";

pub(crate) fn build_runtime_wiring_with_storage_retention(
    storage_config: &StorageConfig,
    profiles: DaemonProfileRegistry,
    ebpf_config: EbpfCollectorConfig,
    payload_config: PayloadConfig,
    active_trace_max: u32,
    diagnostic_log_level: DiagnosticLogLevel,
    seccomp_notify: SeccompNotifyConfig,
    process_seccomp: ProcessSeccompConfig,
    agent_invocation: AgentInvocationConfig,
    semantic_retention: SemanticRetentionConfig,
    idle_detection: IdleDetectionConfig,
    fsm_config: FsmConfig,
    file_observation: FileObservationConfig,
    application_protocol: ApplicationProtocolConfig,
    resource_metrics: resource_profiling::ResourceProfilingConfig,
    storage_retention: StorageRetentionConfig,
    plugin_alert_runtime: PluginAlertRuntimeConfig,
    alert_forwarding_config: AlertForwardingConfig,
    trace_finalization: TraceFinalizationConfig,
    shutdown_runtime_timeout_ms: u64,
    workload_diagnostics: WorkloadDiagnostics,
    access_control: AccessControlConfig,
    enforcement: EnforcementConfig,
    command_control: CommandControlConfig,
    network_control: NetworkControlConfig,
) -> Result<DaemonRuntimeWiring<StorageAttachService>, ControlError> {
    build_runtime_wiring_with_attach_service(
        storage_config,
        profiles,
        ebpf_config,
        payload_config,
        active_trace_max,
        diagnostic_log_level,
        seccomp_notify,
        process_seccomp,
        agent_invocation,
        semantic_retention,
        idle_detection,
        fsm_config,
        file_observation,
        application_protocol,
        resource_metrics,
        storage_retention,
        plugin_alert_runtime,
        alert_forwarding_config,
        trace_finalization,
        shutdown_runtime_timeout_ms,
        workload_diagnostics,
        access_control,
        enforcement,
        command_control,
        network_control,
        None,
    )
}

pub(crate) fn build_runtime_wiring_with_provider_rule_set_and_storage_retention(
    storage_config: &StorageConfig,
    profiles: DaemonProfileRegistry,
    ebpf_config: EbpfCollectorConfig,
    payload_config: PayloadConfig,
    active_trace_max: u32,
    diagnostic_log_level: DiagnosticLogLevel,
    seccomp_notify: SeccompNotifyConfig,
    process_seccomp: ProcessSeccompConfig,
    agent_invocation: AgentInvocationConfig,
    semantic_retention: SemanticRetentionConfig,
    idle_detection: IdleDetectionConfig,
    fsm_config: FsmConfig,
    file_observation: FileObservationConfig,
    application_protocol: ApplicationProtocolConfig,
    resource_metrics: resource_profiling::ResourceProfilingConfig,
    storage_retention: StorageRetentionConfig,
    plugin_alert_runtime: PluginAlertRuntimeConfig,
    alert_forwarding_config: AlertForwardingConfig,
    trace_finalization: TraceFinalizationConfig,
    shutdown_runtime_timeout_ms: u64,
    workload_diagnostics: WorkloadDiagnostics,
    access_control: AccessControlConfig,
    enforcement: EnforcementConfig,
    command_control: CommandControlConfig,
    network_control: NetworkControlConfig,
    provider_rule_set: &ProviderRuleSetConfig,
) -> Result<DaemonRuntimeWiring<StorageAttachService>, ControlError> {
    let rules = load_rules(&provider_rule_set.rules_path)
        .map_err(|message| ControlError::new("provider_rules", message))?;
    let classifier = RuleSetClassifier::new(RuleSetAdapterConfig::from(provider_rule_set), rules);
    build_runtime_wiring_with_attach_service(
        storage_config,
        profiles,
        ebpf_config,
        payload_config,
        active_trace_max,
        diagnostic_log_level,
        seccomp_notify,
        process_seccomp,
        agent_invocation,
        semantic_retention,
        idle_detection,
        fsm_config,
        file_observation,
        application_protocol,
        resource_metrics,
        storage_retention,
        plugin_alert_runtime,
        alert_forwarding_config,
        trace_finalization,
        shutdown_runtime_timeout_ms,
        workload_diagnostics,
        access_control,
        enforcement,
        command_control,
        network_control,
        Some(Box::new(classifier)),
    )
}

fn build_runtime_wiring_with_attach_service(
    storage_config: &StorageConfig,
    profiles: DaemonProfileRegistry,
    ebpf_config: EbpfCollectorConfig,
    payload_config: PayloadConfig,
    active_trace_max: u32,
    diagnostic_log_level: DiagnosticLogLevel,
    seccomp_notify: SeccompNotifyConfig,
    process_seccomp: ProcessSeccompConfig,
    agent_invocation: AgentInvocationConfig,
    semantic_retention: SemanticRetentionConfig,
    idle_detection: IdleDetectionConfig,
    fsm_config: FsmConfig,
    file_observation: FileObservationConfig,
    application_protocol: ApplicationProtocolConfig,
    resource_metrics: resource_profiling::ResourceProfilingConfig,
    storage_retention: StorageRetentionConfig,
    plugin_alert_runtime: PluginAlertRuntimeConfig,
    alert_forwarding_config: AlertForwardingConfig,
    trace_finalization: TraceFinalizationConfig,
    shutdown_runtime_timeout_ms: u64,
    workload_diagnostics: WorkloadDiagnostics,
    access_control_config: AccessControlConfig,
    enforcement_config: EnforcementConfig,
    command_control_config: CommandControlConfig,
    network_control_config: NetworkControlConfig,
    provider_classifier: Option<Box<dyn ProviderClassifier>>,
) -> Result<DaemonRuntimeWiring<StorageAttachService>, ControlError> {
    super::tls_sync::configure_fd_limit(&payload_config.tls, active_trace_max)?;
    let storage_config = storage_config.clone().with_payload_retention_limits(
        storage_core::PayloadRetentionLimits {
            tls: payload_config.tls.retention_max_bytes_per_trace,
            socket: payload_config.socket.retention_max_bytes_per_trace,
            stdio: payload_config.stdio.retention_max_bytes_per_trace,
        },
        active_trace_max as usize,
    );
    let mut storage = open_storage_backend(&storage_config, StorageOpenMode::ReadWrite)
        .map_err(|error| ControlError::new(error.stage, error.message))?;
    let fsm = crate::services::fsm::FsmService::start(fsm_config, storage_config.clone());
    let trace_id_seed = storage
        .next_trace_id_seed()
        .map_err(|error| ControlError::new(error.stage, error.message))?;
    let payload_segment_id_seed = storage
        .next_payload_segment_id_seed()
        .map_err(|error| ControlError::new(error.stage, error.message))?;
    let access_control_config = &access_control_config.resolve(
        enforcement_config.enabled,
        command_control_config.enabled,
        network_control_config.enabled,
    );
    // Open internal files before fanotify starts intercepting permission events.
    let resource_service =
        ResourceProfilingAdapter::new(resource_metrics.clone(), storage.as_mut())?;
    let enforcement = FileEnforcementService::new(
        enforcement_config.clone(),
        access_control_config.file.clone(),
    )?;
    let export_runtime = ExportRuntime::new(Vec::new());
    let alert_forwarding = AlertForwardingService::start(alert_forwarding_config)?;
    let sandbox_alert_forwarding = alert_forwarding.plugin();

    let mut attach_service = match provider_classifier {
        Some(provider_classifier) => StorageAttachService::new_with_provider_classifier(
            profiles.clone(),
            storage,
            storage_config.clone(),
            ebpf_config.clone(),
            payload_config.clone(),
            active_trace_max,
            diagnostic_log_level,
            seccomp_notify.clone(),
            process_seccomp.clone(),
            agent_invocation.clone(),
            semantic_retention.clone(),
            idle_detection.clone(),
            file_observation.clone(),
            application_protocol.clone(),
            resource_service,
            storage_retention.clone(),
            plugin_alert_runtime,
            alert_forwarding.clone(),
            trace_finalization,
            shutdown_runtime_timeout_ms,
            workload_diagnostics.clone(),
            access_control_config.clone(),
            enforcement_config.clone(),
            enforcement,
            command_control_config.clone(),
            network_control_config.clone(),
            export_runtime,
            fsm.clone(),
            provider_classifier,
            true,
        )?,
        None => StorageAttachService::new(
            profiles.clone(),
            storage,
            storage_config.clone(),
            ebpf_config.clone(),
            payload_config.clone(),
            active_trace_max,
            diagnostic_log_level,
            seccomp_notify.clone(),
            process_seccomp.clone(),
            agent_invocation.clone(),
            semantic_retention.clone(),
            idle_detection.clone(),
            file_observation.clone(),
            application_protocol.clone(),
            resource_service,
            storage_retention,
            plugin_alert_runtime,
            alert_forwarding.clone(),
            trace_finalization,
            shutdown_runtime_timeout_ms,
            workload_diagnostics.clone(),
            access_control_config.clone(),
            enforcement_config.clone(),
            enforcement,
            command_control_config.clone(),
            network_control_config.clone(),
            export_runtime,
            fsm.clone(),
        )?,
    };
    // Startup recovery may have persisted lifecycle records and diagnostics.
    // Seed the live allocator after constructing the service to avoid reusing IDs.
    let event_id_seed = attach_service
        .storage
        .next_event_id_seed()
        .map_err(|error| ControlError::new(error.stage, error.message))?;
    let diagnostic_id_seed = attach_service
        .storage
        .next_diagnostic_id_seed()
        .map_err(|error| ControlError::new(error.stage, error.message))?;
    attach_service.set_id_seeds(event_id_seed, diagnostic_id_seed);
    attach_service.set_payload_segment_id_seed(payload_segment_id_seed);
    attach_service.preflight_host_ebpf();
    if access_control_config.uses_lsm() {
        attach_service.require_lsm_preflight()?;
    }
    let mut available_collectors = Vec::new();
    if ebpf_config.enabled
        && attach_service.collector_ready()
        && attach_service.any_host_ebpf_preflight_available()
    {
        available_collectors.push(attach_service.collector_name());
    }
    if payload_config.tls.enabled && payload_config.tls.capture_backend.is_sync() {
        available_collectors.push(TLS_SYNC_COLLECTOR_NAME.to_string());
    }
    if application_protocol.enabled {
        available_collectors.push(APPLICATION_PROTOCOL_COLLECTOR_NAME.to_string());
    }
    if resource_metrics.workload_enabled() {
        available_collectors.push(RESOURCE_METRICS_COLLECTOR_NAME.to_string());
    }
    if access_control_config.file.open.is_fanotify()
        || !access_control_config.file.seccomp_syscalls().is_empty()
    {
        available_collectors.push(ENFORCEMENT_COLLECTOR_NAME.to_string());
    }
    if process_seccomp.enabled
        || (command_control_config.enabled && access_control_config.command.exec.is_seccomp())
    {
        available_collectors.push(PROCESS_SECCOMP_COLLECTOR_NAME.to_string());
    }
    if network_control_config.enabled && access_control_config.network.connect.is_seccomp() {
        available_collectors.push(
            NetworkControlService::descriptor()
                .name
                .as_str()
                .to_string(),
        );
    }

    let mut collector_descriptors = Vec::new();
    if access_control_config.uses_lsm() {
        available_collectors
            .push(super::access_control::LsmAccessControl::COLLECTOR_NAME.to_string());
        collector_descriptors.push(super::access_control::LsmAccessControl::descriptor(
            access_control_config.file.uses_lsm(),
            access_control_config.command.exec.is_lsm(),
            access_control_config.network.connect.is_lsm(),
        ));
    }
    if process_seccomp.enabled
        || (command_control_config.enabled && access_control_config.command.exec.is_seccomp())
    {
        collector_descriptors.push(process_seccomp_descriptor(
            process_seccomp.enabled,
            command_control_config.enabled && access_control_config.command.exec.is_seccomp(),
        ));
    }
    if ebpf_config.enabled {
        collector_descriptors.push(attach_service.collector_descriptor());
    }
    if payload_config.tls.enabled && payload_config.tls.capture_backend.is_sync() {
        collector_descriptors.push(tls_sync_descriptor());
    }
    if application_protocol.enabled {
        collector_descriptors.push(application_protocol_descriptor(&application_protocol));
    }
    if resource_metrics.workload_enabled() {
        collector_descriptors.push(resource_metrics_descriptor());
    }
    if access_control_config.file.open.is_fanotify()
        || !access_control_config.file.seccomp_syscalls().is_empty()
    {
        collector_descriptors.push(enforcement_descriptor(&access_control_config.file));
    }
    if network_control_config.enabled && access_control_config.network.connect.is_seccomp() {
        collector_descriptors.push(NetworkControlService::descriptor());
    }

    Ok(DaemonRuntimeWiring {
        trace_runtime: trace_runtime::TraceRuntime::new(collector_descriptors, trace_id_seed),
        attach_service,
        active_trace_max,
        available_collectors,
        loaded_policy_plugins: Vec::new(),
        storage_ready: true,
        alert_forwarding: sandbox_alert_forwarding,
    })
}

fn process_seccomp_descriptor(
    process_observation_enabled: bool,
    command_control_enabled: bool,
) -> CollectorDescriptor {
    let mut capabilities = Vec::new();
    if process_observation_enabled {
        capabilities.push(CapabilityDescriptor::new(
            Capability::ProcExecContext,
            vec![CapabilityField::new(
                "exec_argv_context",
                GuaranteeClass::GuaranteedByTransportCollector,
            )],
        ));
    }
    if command_control_enabled {
        capabilities.push(CapabilityDescriptor::new(
            Capability::EnforcementCommandExecutionSeccomp,
            vec![
                CapabilityField::new(
                    "resolved_executable",
                    GuaranteeClass::GuaranteedByTransportCollector,
                ),
                CapabilityField::new("decision", GuaranteeClass::GuaranteedByTransportCollector),
            ],
        ));
    }
    CollectorDescriptor {
        name: CollectorName::new(PROCESS_SECCOMP_COLLECTOR_NAME),
        capabilities,
        supports_existing_pid_attach: false,
    }
}

fn tls_sync_descriptor() -> CollectorDescriptor {
    CollectorDescriptor {
        name: CollectorName::new(TLS_SYNC_COLLECTOR_NAME),
        capabilities: vec![CapabilityDescriptor::new(
            Capability::TlsPlaintextPayload,
            vec![CapabilityField::new(
                "tls_plaintext_segment",
                GuaranteeClass::RequiresPayloadCollector,
            )],
        )],
        supports_existing_pid_attach: false,
    }
}

fn resource_metrics_descriptor() -> CollectorDescriptor {
    CollectorDescriptor {
        name: CollectorName::new(RESOURCE_METRICS_COLLECTOR_NAME),
        capabilities: vec![CapabilityDescriptor::new(
            Capability::ResourceMetrics,
            vec![
                CapabilityField::new(
                    "process_cpu_percent",
                    GuaranteeClass::AvailableWhenMetadataObservable,
                ),
                CapabilityField::new(
                    "process_memory_rss_vsz",
                    GuaranteeClass::AvailableWhenMetadataObservable,
                ),
            ],
        )],
        supports_existing_pid_attach: true,
    }
}

fn application_protocol_descriptor(config: &ApplicationProtocolConfig) -> CollectorDescriptor {
    let mut capabilities = Vec::new();
    if config.http1_enabled {
        capabilities.push(CapabilityDescriptor::new(
            Capability::NetApplicationPlaintextHttp,
            vec![CapabilityField::new(
                "http_1_semantic_event",
                GuaranteeClass::RequiresPayloadCollector,
            )],
        ));
    }
    if config.http2_enabled {
        capabilities.push(CapabilityDescriptor::new(
            Capability::NetApplicationHttp2Frames,
            vec![
                CapabilityField::new("http_2_frame", GuaranteeClass::RequiresPayloadCollector),
                CapabilityField::new("http_2_data", GuaranteeClass::RequiresPayloadCollector),
            ],
        ));
    }
    CollectorDescriptor {
        name: CollectorName::new(APPLICATION_PROTOCOL_COLLECTOR_NAME),
        capabilities,
        supports_existing_pid_attach: true,
    }
}
