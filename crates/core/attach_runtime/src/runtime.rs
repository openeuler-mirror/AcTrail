//! Plan production admission using component capabilities and launch requirements.

use config_core::capture_profile::LaunchSeccompRequirements;
use model_core::capability::{Capability, RequestMode};
use trace_runtime::TraceRuntime;

use crate::contracts::{
    AdmissionComponents, AdmissionError, AdmissionMode, AdmissionRequest, PreparedAdmission,
};
use collector_instance::TlsPreparation;
use process_identity::{ProcessIdentityLookup, ProcessTargetObserver, ProcessTargetResolver};

#[path = "operation.rs"]
mod operation;

#[path = "completion.rs"]
mod completion;
#[path = "initialization.rs"]
mod initialization;

/// Coordinates one admission turn using borrowed authoritative components.
/// Returned waiting operations own their temporary data, releasing all component
/// borrows so the host can continue processing live events between turns.
pub struct AttachRuntime<'a, P, C> {
    components: AdmissionComponents<'a, P, C>,
    traces: &'a mut TraceRuntime,
    launch_requirements: &'a LaunchSeccompRequirements,
    host_collector_name: &'a str,
}

impl<'a, P, C> AttachRuntime<'a, P, C>
where
    P: ProcessTargetObserver + ProcessTargetResolver + ProcessIdentityLookup,
    C: TlsPreparation,
{
    pub fn new(
        traces: &'a mut TraceRuntime,
        launch_requirements: &'a LaunchSeccompRequirements,
        host_collector_name: &'a str,
        components: AdmissionComponents<'a, P, C>,
    ) -> Self {
        Self {
            components,
            traces,
            launch_requirements,
            host_collector_name,
        }
    }

    /// Rejects capabilities incompatible with the admission mode, then negotiates
    /// collectors and selects the host binding requests. Rejection has no side effects.
    fn prepare_admission(
        &self,
        request: AdmissionRequest,
    ) -> Result<PreparedAdmission, AdmissionError> {
        self.validate_mode(&request)?;
        let sensor_plan = self
            .traces
            .negotiate(&request.profile)
            .map_err(AdmissionError::Negotiation)?;
        let host_collector_requests = sensor_plan.collector_requests(
            &request.profile.capability_requests,
            self.host_collector_name,
        );
        if request.has_static_tls_plans && host_collector_requests.is_empty() {
            return Err(AdmissionError::StaticTlsRequiresCollector);
        }
        Ok(PreparedAdmission {
            mode: request.mode,
            profile: request.profile,
            sensor_plan,
            host_collector_requests,
        })
    }

    fn validate_mode(&self, request: &AdmissionRequest) -> Result<(), AdmissionError> {
        if request.mode == AdmissionMode::StoppedLaunch {
            return Ok(());
        }
        let requested = |capabilities: &[Capability]| {
            request.profile.capability_requests.iter().any(|request| {
                request.mode != RequestMode::Disabled && capabilities.contains(&request.capability)
            })
        };
        if requested(&[
            Capability::EnforcementFilePermissionLsm,
            Capability::EnforcementCommandExecutionLsm,
            Capability::EnforcementNetworkConnectLsm,
        ]) {
            return Err(AdmissionError::LsmRequiresLaunch);
        }
        if self.launch_requirements.payload_tls && requested(&[Capability::TlsPlaintextPayload]) {
            return Err(AdmissionError::TlsRequiresLaunch);
        }
        if requested(&[
            Capability::EnforcementFileMkdirSeccomp,
            Capability::EnforcementFileRmdirSeccomp,
            Capability::EnforcementCommandExecutionSeccomp,
        ]) {
            return Err(AdmissionError::CommandRequiresLaunch);
        }
        if requested(&[Capability::EnforcementNetworkConnectSeccomp]) {
            return Err(AdmissionError::NetworkRequiresLaunch);
        }
        Ok(())
    }
}
