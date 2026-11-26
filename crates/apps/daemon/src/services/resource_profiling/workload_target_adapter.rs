//! Projects public trace decisions and process coordinates into resource targets.

use ebpf_collector::procfs::ProcfsIdentityReader;
use model_core::{
    capability::Capability,
    ids::TraceId,
    process::{HostProcessCoordinates, ProcessIdentity},
};
use process_identity::ProcessIdentityLookup;
use resource_profiling::{ProfilingError, VerifiedProcessTarget, WorkloadTarget, WorkloadTargets};
use trace_runtime::TraceRuntime;

pub(super) struct WorkloadTargetAdapter<'a> {
    traces: &'a TraceRuntime,
    identities: Option<&'a dyn ProcessIdentityLookup>,
}
impl<'a> WorkloadTargetAdapter<'a> {
    pub(super) fn new(
        traces: &'a TraceRuntime,
        identities: Option<&'a dyn ProcessIdentityLookup>,
    ) -> Self {
        Self { traces, identities }
    }
    /// Projects the current trace into the resource component's public input.
    fn target(traces: &TraceRuntime, id: TraceId) -> Option<WorkloadTarget> {
        let trace = traces.trace_record(id)?;
        Some(WorkloadTarget::from_trace_record(
            trace,
            traces.has_capability(id, &Capability::ResourceMetrics),
        ))
    }
}
impl WorkloadTargets for WorkloadTargetAdapter<'_> {
    fn traces(&self) -> Vec<WorkloadTarget> {
        self.traces
            .list_trace_records()
            .into_iter()
            .filter_map(|trace| Self::target(self.traces, trace.trace_id))
            .collect()
    }
    fn contains_trace(&self, id: TraceId) -> bool {
        self.traces.trace_record(id).is_some()
    }
    fn coordinates(
        &self,
        identity: ProcessIdentity,
    ) -> Result<Option<HostProcessCoordinates>, ProfilingError> {
        let Some(mut host) = self
            .identities
            .and_then(|identities| identities.record(identity))
            .and_then(|record| record.host.clone())
        else {
            return Ok(None);
        };
        host.start_time_ticks = ProcfsIdentityReader
            .expected_start_time_ticks(&host)
            .ok_or_else(|| {
                ProfilingError::new(
                    "process_identity",
                    "expected process generation unavailable",
                )
            })?;
        Ok(Some(host))
    }
    fn process_targets(
        &self,
        target: &WorkloadTarget,
        include_children: bool,
    ) -> Vec<VerifiedProcessTarget> {
        let identities = if include_children {
            self.traces
                .capturable_processes(target.trace_id)
                .collect::<Vec<_>>()
        } else {
            vec![target.root]
        };
        identities
            .into_iter()
            .filter_map(|identity| {
                let host = self.coordinates(identity).ok().flatten()?;
                Some(VerifiedProcessTarget::new(
                    identity,
                    host.pid,
                    host.start_time_ticks,
                ))
            })
            .collect()
    }
    fn root_is_gone(&self, root: ProcessIdentity) -> Result<bool, ProfilingError> {
        let Some(identities) = self.identities else {
            return Err(ProfilingError::new(
                "process_identity",
                "identity provider unavailable",
            ));
        };
        let Some(host) = identities
            .record(root)
            .and_then(|record| record.host.as_ref())
        else {
            return Ok(true);
        };
        let Some(expected) = ProcfsIdentityReader.expected_start_time_ticks(host) else {
            return Err(ProfilingError::new(
                "process_identity",
                "cannot establish expected process generation",
            ));
        };
        resource_profiling::ProcfsProcessLiveness::is_gone(&VerifiedProcessTarget::new(
            root, host.pid, expected,
        ))
        .map_err(|message| ProfilingError::new("resource_procfs_liveness", message))
    }
}
