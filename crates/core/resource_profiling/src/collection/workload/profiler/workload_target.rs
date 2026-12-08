//! Public resource observation targets and the provider used during sampling.

use crate::{ProfilingError, VerifiedProcessTarget};
use model_core::{
    ids::TraceId,
    process::{HostProcessCoordinates, ProcessIdentity},
};
#[derive(Clone, Copy)]
pub struct WorkloadTarget {
    pub trace_id: TraceId,
    pub root: ProcessIdentity,
    pub is_container: bool,
    pub requests_resources: bool,
    pub draining: bool,
    pub terminal: bool,
}
impl WorkloadTarget {
    /// Projects public trace metadata with the caller's negotiated resource decision.
    pub fn from_trace_record(
        trace: &model_core::trace::TraceRecord,
        requests_resources: bool,
    ) -> Self {
        Self {
            trace_id: trace.trace_id,
            root: trace.root_process_identity,
            is_container: trace.root_container_id.is_some(),
            requests_resources,
            draining: trace.lifecycle_state == model_core::trace::TraceLifecycleState::Draining,
            terminal: trace.lifecycle_state.is_terminal(),
        }
    }
}
pub trait WorkloadTargets {
    fn traces(&self) -> Vec<WorkloadTarget>;
    fn contains_trace(&self, id: TraceId) -> bool;
    fn process_targets(
        &self,
        target: &WorkloadTarget,
        include_children: bool,
    ) -> Vec<VerifiedProcessTarget>;
    fn coordinates(
        &self,
        root: ProcessIdentity,
    ) -> Result<Option<HostProcessCoordinates>, ProfilingError>;
    fn root_is_gone(&self, root: ProcessIdentity) -> Result<bool, ProfilingError>;
}
