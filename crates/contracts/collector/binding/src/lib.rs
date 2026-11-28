//! Trace-to-collector binding contracts.

mod prepared;
pub use prepared::{DynamicTlsProbePlan, PreparedTraceBinding, TraceBindingTarget};

use std::time::SystemTime;

use collector_capability::CollectorDescriptor;
use model_core::capability::CapabilityRequest;
use model_core::ids::TraceId;
use model_core::process::{ProcessIdentity, ProcessObservation};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TraceBindingRequest {
    pub trace_id: TraceId,
    pub root_identity: ProcessIdentity,
    pub root_observation: ProcessObservation,
    pub root_namespace_pid: u32,
    pub requested_capabilities: Vec<CapabilityRequest>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TraceBindingHandle {
    pub collector: CollectorDescriptor,
    pub bound_at: SystemTime,
}
