//! Owns trace activation, bootstrap health, and atomic admission delivery.

use model_core::diagnostics::DiagnosticKind;
use model_core::trace::TraceLifecycleState;
use std::time::SystemTime;

use crate::TraceRuntime;
use crate::contracts::{
    AdmittedTrace, BeginTraceAdmission, TraceAdmission, TraceAdmissionError, TraceAdmissionRecords,
    TraceAdmissionRepository,
};

impl TraceRuntime {
    /// Allocates a trace ID and publishes a complete Starting entry with its initial members.
    /// Missing parent observations are omitted from membership. Creation failure consumes
    /// the reserved ID but publishes no entry; no persistent records are written here.
    pub fn begin_admission(
        &mut self,
        request: BeginTraceAdmission,
    ) -> Result<model_core::ids::TraceId, super::RegistryError> {
        let trace_id = self.reserve_trace_id();
        let mut entry = super::TraceEntry::create(trace_id, request.metadata, request.sensor_plan)?;
        for process in request.descendants {
            let Some(parent) = process.parent else {
                continue;
            };
            entry
                .memberships
                .insert(model_core::process::ProcessMembership::inherited(
                    trace_id,
                    process.identity,
                    parent,
                    request.observed_at,
                ));
        }
        self.traces.insert(trace_id, entry);
        Ok(trace_id)
    }

    /// Activates one prepared trace and commits its process, trace, and membership facts.
    /// Publishes Active only after persistence succeeds. A persistence failure marks
    /// this Starting trace Failed; the caller releases its prepared external resources.
    /// Invalid lifecycle requests leave the existing trace unchanged.
    pub fn complete_admission<R: TraceAdmissionRepository>(
        &mut self,
        request: TraceAdmission,
        repository: &mut R,
    ) -> Result<AdmittedTrace, TraceAdmissionError<R::Error>> {
        let diagnostic = (!request.launch_mode
            || matches!(request.bootstrap_kind, DiagnosticKind::BootstrapPartial))
        .then_some(request.bootstrap_kind);
        let entry = self
            .traces
            .get_mut(&request.trace_id)
            .ok_or(TraceAdmissionError::MissingTrace)?;
        let mut trace = entry.trace.clone();
        crate::state_machine::start_trace(&mut trace, request.started_at).map_err(|error| {
            TraceAdmissionError::Activate(super::RegistryError::InvalidStateTransition(error))
        })?;
        if diagnostic.is_some() {
            crate::state_machine::degrade_trace(&mut trace);
        }
        let memberships = entry
            .memberships
            .memberships()
            .cloned()
            .map(|mut member| {
                member.activate();
                member
            })
            .collect();
        if let Err(error) = repository.persist(TraceAdmissionRecords {
            trace: trace.clone(),
            memberships,
            processes: request.processes,
        }) {
            // start_trace proved Starting, and persistence cannot mutate this registry.
            entry.trace.lifecycle_state = TraceLifecycleState::Failed;
            entry.trace.timings.failed_at = Some(SystemTime::now());
            return Err(TraceAdmissionError::Persistence(error));
        }
        entry.trace = trace;
        entry.launch_mode = request.launch_mode;
        entry.memberships.activate_all();
        let result = AdmittedTrace {
            trace: entry.trace.clone(),
            tls_event_token: entry.tls_event_token.clone(),
            bootstrap_diagnostic: diagnostic,
        };
        Ok(result)
    }
}
