//! Connects resource operations to application persistence and target providers.

use super::{
    scope_persistence_adapter::ScopePersistenceAdapter,
    workload_target_adapter::WorkloadTargetAdapter,
};
use control_contract::reply::ControlError;
use model_core::{ids::TraceId, process::HostProcessCoordinates};
use process_identity::ProcessIdentityLookup;
use resource_profiling::ManagedScopePersistence;
use resource_profiling::contracts::{ResourceAdmission, ResourceBindingRecords};
use resource_profiling::model::resource_scope::TraceResourceScope;
use resource_profiling::{
    ProfilingError, ResourceCompletionPoll, ResourceMetricsDrain, ResourceProfilingConfig,
    ResourceProfilingFactory, ResourceProfilingService, WorkloadTarget,
};
use storage_core::StorageBackend;
use trace_runtime::TraceRuntime;
pub(in crate::services) const COLLECTOR_NAME: &str = "resource-sampler";
pub(in crate::services) struct ResourceProfilingAdapter {
    inner: ResourceProfilingService,
}
impl ResourceProfilingAdapter {
    pub(in crate::services) fn new(
        config: ResourceProfilingConfig,
        storage: &mut dyn StorageBackend,
    ) -> Result<Self, ControlError> {
        Ok(Self {
            inner: ResourceProfilingFactory::build(
                config,
                &mut ScopePersistenceAdapter { storage },
            )
            .map_err(Self::error)?,
        })
    }
    fn error(error: ProfilingError) -> ControlError {
        ControlError::new(error.code, error.message)
    }
    fn coordinates(
        coordinates: &HostProcessCoordinates,
    ) -> Result<HostProcessCoordinates, ProfilingError> {
        let mut result = coordinates.clone();
        result.start_time_ticks = ebpf_collector::procfs::ProcfsIdentityReader
            .expected_start_time_ticks(coordinates)
            .ok_or_else(|| {
                ProfilingError::new(
                    "resource_identity",
                    "expected process generation unavailable",
                )
            })?;
        Ok(result)
    }
    pub(in crate::services) fn drain_due(
        &mut self,
        traces: &TraceRuntime,
        identities: &dyn ProcessIdentityLookup,
        storage: &mut dyn StorageBackend,
    ) -> Result<ResourceMetricsDrain, ControlError> {
        self.inner
            .drain_due(
                &WorkloadTargetAdapter::new(traces, Some(identities)),
                &mut ScopePersistenceAdapter { storage },
            )
            .map_err(Self::error)
    }
    pub(in crate::services) fn poll_finalizations(
        &mut self,
        traces: &TraceRuntime,
        identities: &dyn ProcessIdentityLookup,
    ) -> Result<ResourceCompletionPoll, ControlError> {
        self.inner
            .poll_finalizations(&WorkloadTargetAdapter::new(traces, Some(identities)))
            .map_err(Self::error)
    }
    pub(in crate::services) fn poll_v2_binding_finalizations(
        &mut self,
        traces: &TraceRuntime,
        identities: &dyn ProcessIdentityLookup,
        storage: &mut dyn StorageBackend,
    ) -> Result<Vec<TraceId>, ControlError> {
        self.inner
            .poll_v2_binding_finalizations(
                &WorkloadTargetAdapter::new(traces, Some(identities)),
                &mut ScopePersistenceAdapter { storage },
            )
            .map_err(Self::error)
    }
    pub(in crate::services) fn poll_v1_binding_finalizations(
        &mut self,
        traces: &TraceRuntime,
        identities: &dyn ProcessIdentityLookup,
        storage: &mut dyn StorageBackend,
    ) -> Vec<TraceId> {
        self.inner.poll_v1_binding_finalizations(
            &WorkloadTargetAdapter::new(traces, Some(identities)),
            &mut ScopePersistenceAdapter { storage },
        )
    }
    pub(in crate::services) fn prune_forgotten(&mut self, traces: &TraceRuntime) {
        self.inner
            .prune_forgotten(&WorkloadTargetAdapter::new(traces, None));
    }
    pub(in crate::services) fn finish_finalization(&mut self, id: TraceId, remove: bool) {
        self.inner.finish_finalization(id, remove)
    }
    pub(in crate::services) fn finish_v2_binding_finalization(&mut self, id: TraceId) {
        self.inner.finish_v2_binding_finalization(id)
    }
    pub(in crate::services) fn resource_barrier_ready(&self, id: TraceId) -> bool {
        self.inner.resource_barrier_ready(id)
    }
    pub(in crate::services) fn completed_managed_barrier(&self, id: TraceId) -> bool {
        self.inner.completed_managed_barrier(id)
    }
    pub(in crate::services) fn has_pending_barrier(&self, id: TraceId) -> bool {
        self.inner.has_pending_barrier(id)
    }
    pub(in crate::services) fn binding_barrier_ready(&self, id: TraceId) -> bool {
        self.inner.binding_barrier_ready(id)
    }
    pub(in crate::services) fn force_pending_finalizations_due(&mut self) {
        self.inner.force_pending_finalizations_due()
    }
    pub(in crate::services) fn poll_timeout(&self) -> Option<std::time::Duration> {
        self.inner.poll_timeout()
    }
    pub(in crate::services) fn has_pending_v1_binding_finalizations(&self) -> bool {
        self.inner.has_pending_v1_binding_finalizations()
    }
    pub(in crate::services) fn finish_v1_binding_finalization(&mut self, id: TraceId) {
        self.inner.finish_v1_binding_finalization(id)
    }
    pub(in crate::services) fn drain_host_due(&mut self) {
        self.inner.drain_host_due()
    }
}

impl ResourceAdmission for ResourceProfilingAdapter {
    fn admit_stopped_launch(
        &mut self,
        target: &WorkloadTarget,
        coordinates: &HostProcessCoordinates,
        launch: bool,
    ) -> Result<Option<TraceResourceScope>, ProfilingError> {
        self.inner
            .admit_stopped_launch(target, &Self::coordinates(coordinates)?, launch)
    }
    fn admit_binding(
        &mut self,
        target: &WorkloadTarget,
        coordinates: &HostProcessCoordinates,
    ) -> Result<(), ProfilingError> {
        self.inner
            .admit_binding(target, &Self::coordinates(coordinates)?)
    }
    fn binding_records(&self, trace_id: TraceId) -> ResourceBindingRecords {
        self.inner.binding_records(trace_id)
    }
    fn complete_admission(
        &mut self,
        trace_id: TraceId,
        scope: Option<&TraceResourceScope>,
        persistence: &mut dyn ManagedScopePersistence,
    ) -> Result<(), ProfilingError> {
        self.inner.complete_admission(trace_id, scope, persistence)
    }
    fn abort_admission(&mut self, trace_id: TraceId) {
        self.inner.abort_admission(trace_id);
    }
}
