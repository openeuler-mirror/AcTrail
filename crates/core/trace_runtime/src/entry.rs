//! Builds a trace entry and its root membership before registry publication.

use super::{RegistryError, TraceEntry};
use crate::commands::TrackTraceRequest;
use crate::membership::MembershipIndex;
use crate::sensor_plan::SensorPlan;
use model_core::ids::{OtelTraceId, TraceId};
use model_core::process::ProcessMembership;
use model_core::trace::{TlsEventToken, TraceAlertToken, TraceRecord};

impl TraceEntry {
    pub(super) fn create(
        trace_id: TraceId,
        request: TrackTraceRequest,
        sensor_plan: SensorPlan,
    ) -> Result<Self, RegistryError> {
        let mut alert_token = [0_u8; TraceAlertToken::BYTE_COUNT];
        getrandom::fill(&mut alert_token)
            .map_err(|error| RegistryError::TraceIdentityGenerationFailed(error.to_string()))?;
        let mut tls_event_token = [0_u8; TlsEventToken::BYTE_COUNT];
        getrandom::fill(&mut tls_event_token)
            .map_err(|error| RegistryError::TraceIdentityGenerationFailed(error.to_string()))?;
        let mut otel_trace_id = [0_u8; OtelTraceId::BYTE_COUNT];
        getrandom::fill(&mut otel_trace_id)
            .map_err(|error| RegistryError::TraceIdentityGenerationFailed(error.to_string()))?;
        otel_trace_id[6] = (otel_trace_id[6] & 0x0f) | 0x40;
        otel_trace_id[8] = (otel_trace_id[8] & 0x3f) | 0x80;
        let otel_trace_id = OtelTraceId::from_bytes(otel_trace_id).ok_or_else(|| {
            RegistryError::TraceIdentityGenerationFailed(
                "generated OTLP trace identity is all zero".to_string(),
            )
        })?;
        let mut trace = TraceRecord::new(
            trace_id,
            otel_trace_id,
            TraceAlertToken::new(alert_token),
            request.root_identity.clone(),
            request.display_name,
            request.profile_snapshot.profile_name.clone(),
            request.created_at,
        );
        trace.root_pid_namespace = request.root_pid_namespace;
        trace.root_container_id = request.root_container_id;
        trace.root_pod_uid = request.root_pod_uid;
        trace.root_host_id = request.root_host_id;
        trace.root_working_directory = request.root_working_directory;
        for tag in request.tags {
            trace.add_tag(tag);
        }

        let root_membership =
            ProcessMembership::root(trace_id, request.root_identity, request.created_at);
        let memberships = MembershipIndex::new(root_membership);
        Ok(Self {
            trace,
            launch_mode: false,
            profile_snapshot: request.profile_snapshot,
            sensor_plan,
            memberships,
            owner: None,
            tls_event_token: TlsEventToken::new(tls_event_token),
        })
    }
}
