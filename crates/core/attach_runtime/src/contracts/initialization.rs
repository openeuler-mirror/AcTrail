//! Inputs and owned intermediate facts for starting one admission.

use super::{AdmissionMode, PreparedAdmission};
use model_core::{
    capability::CapabilityRequest,
    diagnostics::DiagnosticKind,
    ids::{TraceId, TraceName},
    process::{ProcessObservation, ProcessRecord},
};
use process_identity::ProcessSelector;
use std::collections::BTreeSet;
use std::os::fd::OwnedFd;

/// Authorized request metadata and the plan selected for this admission.
pub(crate) struct PlannedAttachment {
    pub target: ProcessSelector,
    pub display_name: TraceName,
    pub tags: BTreeSet<String>,
    pub host_id: Option<String>,
    pub plan: PreparedAdmission,
    pub launch_pidfd: Option<OwnedFd>,
}

/// Registered process facts for the Starting trace, consumed by completion.
/// The trace and identity registries remain the authoritative runtime state.
pub(crate) struct StartedAttachment {
    pub(crate) trace_id: TraceId,
    pub(crate) root: ProcessObservation,
    pub(crate) root_namespace_pid: u32,
    pub(crate) processes: Vec<ProcessRecord>,
    pub(crate) bootstrap_kind: DiagnosticKind,
    pub(crate) mode: AdmissionMode,
    pub(crate) host_collector_requests: Vec<CapabilityRequest>,
}
