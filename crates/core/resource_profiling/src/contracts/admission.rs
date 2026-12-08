//! Resource admission inputs, atomic binding records and completion promises.

use crate::model::{
    cgroup_v1_binding::CgroupV1Binding, cgroup_v2_binding::CgroupV2Binding,
    resource_scope::TraceResourceScope,
};
use crate::{ManagedScopePersistence, ProfilingError, WorkloadTarget};
use model_core::{ids::TraceId, process::HostProcessCoordinates};

/// One-time snapshots to commit atomically with trace admission records.
#[derive(Default)]
pub struct ResourceBindingRecords {
    pub v1: Option<CgroupV1Binding>,
    pub v2: Option<CgroupV2Binding>,
}

/// Owns resource admission decisions and prepared state. Callers supply verified
/// host coordinates; runtime state remains in the implementing component.
pub trait ResourceAdmission {
    /// Prepares managed scopes or external bindings for a stopped launch.
    /// Returns None for non-launch or unrequested resource observation.
    fn admit_stopped_launch(
        &mut self,
        target: &WorkloadTarget,
        coordinates: &HostProcessCoordinates,
        launch: bool,
    ) -> Result<Option<TraceResourceScope>, ProfilingError>;
    /// Prepares an external binding for an existing process when resources are requested.
    fn admit_binding(
        &mut self,
        target: &WorkloadTarget,
        coordinates: &HostProcessCoordinates,
    ) -> Result<(), ProfilingError>;
    fn binding_records(&self, trace_id: TraceId) -> ResourceBindingRecords;
    /// After trace commit, persists and activates the optional managed scope or
    /// activates the external binding. The supplied scope belongs to trace_id.
    fn complete_admission(
        &mut self,
        trace_id: TraceId,
        scope: Option<&TraceResourceScope>,
        persistence: &mut dyn ManagedScopePersistence,
    ) -> Result<(), ProfilingError>;
    /// Releases prepared external bindings. Pending managed groups remain owned
    /// until empty; this operation neither moves nor terminates their processes.
    fn abort_admission(&mut self, trace_id: TraceId);
}
