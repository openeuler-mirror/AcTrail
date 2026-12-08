//! Admission plans describe one request without owning component runtime state.

use config_core::trace_snapshot::CaptureProfileSnapshot;
use model_core::capability::CapabilityRequest;
use trace_runtime::{registry::RegistryError, sensor_plan::SensorPlan};

/// Whether collection starts on an already running process or a stopped launch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdmissionMode {
    ExistingProcess,
    StoppedLaunch,
}

/// Facts supplied after the caller has authorized and resolved the profile.
pub struct AdmissionRequest {
    pub profile: CaptureProfileSnapshot,
    pub mode: AdmissionMode,
    /// Explicit probe plans require a negotiated host eBPF collector.
    pub has_static_tls_plans: bool,
}

/// An immutable selection for subsequent preparation, binding and persistence.
/// Producing this value neither allocates a trace ID nor binds any resources.
pub struct PreparedAdmission {
    pub mode: AdmissionMode,
    pub profile: CaptureProfileSnapshot,
    pub sensor_plan: SensorPlan,
    /// Requests assigned to the host collector, preserving profile requirement modes.
    pub host_collector_requests: Vec<CapabilityRequest>,
}

impl PreparedAdmission {
    /// True when neither a host collector nor a virtual collector was selected.
    pub fn is_snapshot_only(&self) -> bool {
        self.sensor_plan.collectors.is_empty()
    }
}

#[derive(Debug)]
pub enum AdmissionError {
    LsmRequiresLaunch,
    TlsRequiresLaunch,
    CommandRequiresLaunch,
    NetworkRequiresLaunch,
    StaticTlsRequiresCollector,
    Negotiation(RegistryError),
}

impl AdmissionError {
    /// Stable failure stage for callers reporting an admission rejection.
    pub fn stage(&self) -> &'static str {
        match self {
            Self::LsmRequiresLaunch => "lsm_launch_required",
            Self::TlsRequiresLaunch => "payload_tls_backend",
            Self::CommandRequiresLaunch => "command_control_backend",
            Self::NetworkRequiresLaunch => "network_control_backend",
            Self::StaticTlsRequiresCollector => "attach_dynamic_tls",
            Self::Negotiation(_) => "negotiate",
        }
    }
}

impl std::fmt::Display for AdmissionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LsmRequiresLaunch => f.write_str("LSM access control requires actrailctl launch so kernel identity binding is ready before execution"),
            Self::TlsRequiresLaunch => f.write_str("TLS plaintext payload capture is only supported by actrailctl launch"),
            Self::CommandRequiresLaunch => f.write_str("command and directory seccomp enforcement require actrailctl launch"),
            Self::NetworkRequiresLaunch => f.write_str("network connect enforcement is only supported by actrailctl launch"),
            Self::StaticTlsRequiresCollector => f.write_str("static TLS plans require the Host eBPF collector"),
            Self::Negotiation(error) => write!(f, "{error:?}"),
        }
    }
}

impl std::error::Error for AdmissionError {}
