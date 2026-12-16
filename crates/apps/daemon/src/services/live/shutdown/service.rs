//! Trace shutdown draining before root removal and collector unbind.

use process_identity::{ProcessIdentityAccess, ProcessIdentityLookup};
use std::time::{Duration, Instant, SystemTime};

use collector_instance::CollectorInstance;
use config_core::daemon::DiagnosticLogLevel;
use control_contract::reply::ControlError;
use model_core::capability::Capability;
use model_core::diagnostics::{DiagnosticKind, DiagnosticRecord, DiagnosticSeverity};
use model_core::ids::TraceId;
use model_core::process::{ExitObservationSource, ExitStatus};
use model_core::trace::TraceLifecycleState;
use recording_runtime::RecordingWriter;
use trace_runtime::commands::RootRemovalRequest;
use trace_runtime::registry::TraceRuntime;

use crate::services::attach::StorageAttachService;

use super::{RuntimeDropDiagnosticDraft, warn_best_effort};

#[path = "progress.rs"]
mod progress;

use progress::{ShutdownDeadline, ShutdownDrainStage, shutdown_deadline_exhausted};

impl StorageAttachService {
    pub(in crate::services) fn shutdown_impl(
        &mut self,
        trace_runtime: &mut TraceRuntime,
    ) -> Result<(), ControlError> {
        let shutdown_started_at = Instant::now();
        let shutdown_deadline =
            ShutdownDeadline::new(shutdown_started_at, self.shutdown_runtime_timeout);
        let mut failures = Vec::new();
        let terminal_budget =
            shutdown_deadline.remaining_budget(self.finalization_shutdown_drain_timeout);
        let terminal_probe = self.begin_shutdown_stage_probe(
            ShutdownDrainStage::TerminalFinalization,
            terminal_budget,
            self.terminal_trace_count(trace_runtime),
            shutdown_started_at,
        );
        let terminal_result =
            self.drain_terminal_finalizations_for_shutdown(trace_runtime, terminal_budget);
        self.finish_shutdown_stage_probe(
            terminal_probe,
            self.terminal_trace_count(trace_runtime),
            terminal_result.as_ref().err(),
        );
        if let Err(error) = terminal_result {
            failures.push(format!(
                "terminal finalization: {}: {}",
                error.code, error.message
            ));
        }
        let unsettled_budget =
            shutdown_deadline.remaining_budget(self.finalization_shutdown_drain_timeout);
        let unsettled_probe = self.begin_shutdown_stage_probe(
            ShutdownDrainStage::UnsettledSemantics,
            unsettled_budget,
            self.unsettled_semantic_trace_count(trace_runtime),
            shutdown_started_at,
        );
        let unsettled_result =
            self.finalize_unsettled_semantics_for_shutdown(trace_runtime, unsettled_budget);
        self.finish_shutdown_stage_probe(
            unsettled_probe,
            self.unsettled_semantic_trace_count(trace_runtime),
            unsettled_result.as_ref().err(),
        );
        if let Err(error) = unsettled_result {
            failures.push(format!(
                "unsettled semantic finalization: {}: {}",
                error.code, error.message
            ));
        }
        let post_trace_budget = shutdown_deadline
            .remaining_budget(self.post_trace_coordinator.shutdown_drain_timeout());
        let post_trace_probe = self.begin_shutdown_stage_probe(
            ShutdownDrainStage::PostTrace,
            post_trace_budget,
            self.post_trace_coordinator.running_instance_ids().len(),
            shutdown_started_at,
        );
        let post_trace_result = self.shutdown_post_trace_runtime_with_timeout(post_trace_budget);
        self.finish_shutdown_stage_probe(
            post_trace_probe,
            self.post_trace_coordinator.running_instance_ids().len(),
            post_trace_result.as_ref().err(),
        );
        if let Err(error) = post_trace_result {
            failures.push(format!(
                "post-trace drain: {}: {}",
                error.code, error.message
            ));
        }
        // Publish the last nonempty loss window before exporters stop, even
        // when its regular reporting deadline has not arrived yet.
        let _ = self.collector.flush_transport();
        if let Err(error) = self.persist_event_transport_loss_diagnostics_impl(trace_runtime, true)
        {
            failures.push(format!(
                "collector loss summary: {}: {}",
                error.code, error.message
            ));
        }
        let export_budget =
            shutdown_deadline.remaining_budget(self.finalization_shutdown_drain_timeout);
        if let Err(error) = self.drain_lsm_audit(trace_runtime) {
            failures.push(format!(
                "LSM audit drain: {}: {}",
                error.code, error.message
            ));
        }
        self.lsm_boundary_alerts
            .finish_all(&self.alert_ingress, trace_runtime);
        self.network_boundary_alerts
            .finish_all(&self.alert_ingress, trace_runtime);
        let export_probe = self.begin_shutdown_stage_probe(
            ShutdownDrainStage::Export,
            export_budget,
            self.export_runtime.plugin_statuses().len(),
            shutdown_started_at,
        );
        self.recording.clear_deliveries();
        let export_result = if export_budget.is_zero() {
            Err(shutdown_deadline_exhausted(ShutdownDrainStage::Export))
        } else {
            let export_drop_report = self
                .export_runtime
                .shutdown_observation_consumers(export_budget);
            let result = self.persist_export_drop_report(export_drop_report);
            if shutdown_deadline.is_expired() {
                Err(shutdown_deadline_exhausted(ShutdownDrainStage::Export))
            } else {
                result
            }
        };
        self.finish_shutdown_stage_probe(export_probe, 0, export_result.as_ref().err());
        if let Err(error) = export_result {
            failures.push(format!(
                "observation exporter drain: {}: {}",
                error.code, error.message
            ));
        }
        let alert_budget = shutdown_deadline.remaining_budget(self.alert_ingress.drain_timeout());
        let alert_probe = self.begin_shutdown_stage_probe(
            ShutdownDrainStage::Alert,
            alert_budget,
            self.shutdown_alert_remaining_count(),
            shutdown_started_at,
        );
        let alert_result = self.shutdown_alert_ingress_with_timeout(alert_budget);
        self.finish_shutdown_stage_probe(
            alert_probe,
            self.shutdown_alert_remaining_count(),
            alert_result.as_ref().err(),
        );
        if let Err(error) = alert_result {
            failures.push(format!("alert drain: {}: {}", error.code, error.message));
        }
        self.alert_forwarding.shutdown();
        if let Some(fsm) = self.fsm.as_ref() {
            fsm.shutdown();
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(ControlError::new("daemon_shutdown", failures.join("; ")))
        }
    }

    fn unsettled_semantic_trace_count(&self, trace_runtime: &TraceRuntime) -> usize {
        trace_runtime
            .list_trace_records()
            .into_iter()
            .filter(|trace| !self.post_trace_coordinator.barrier_ready(trace.trace_id))
            .count()
    }

    fn terminal_trace_count(&self, trace_runtime: &TraceRuntime) -> usize {
        trace_runtime
            .list_trace_records()
            .into_iter()
            .filter(|trace| {
                (trace.lifecycle_state.is_terminal()
                    || (trace.lifecycle_state == TraceLifecycleState::Draining
                        && self.resource_metrics.has_pending_barrier(trace.trace_id)))
                    && !self.finalized_terminal_traces.contains(&trace.trace_id)
            })
            .count()
    }

    fn shutdown_alert_remaining_count(&self) -> usize {
        usize::from(self.alert_ingress.has_outstanding_writes().unwrap_or(true))
    }

    fn finalize_unsettled_semantics_for_shutdown(
        &mut self,
        trace_runtime: &mut TraceRuntime,
        timeout: Duration,
    ) -> Result<(), ControlError> {
        let deadline = Instant::now().checked_add(timeout);
        let mut failures = Vec::new();
        // Active workloads can outlive the daemon. Read the current transport
        // batch before cutting their bindings and ending semantic projection.
        if deadline.is_some_and(|deadline| Instant::now() < deadline) {
            if let Err(error) = self.drain_live_events_impl(trace_runtime) {
                failures.push(format!(
                    "live event drain: {}: {}",
                    error.code, error.message
                ));
            }
        }
        let trace_ids = trace_runtime
            .list_trace_records()
            .into_iter()
            .filter(|trace| !self.post_trace_coordinator.barrier_ready(trace.trace_id))
            .map(|trace| trace.trace_id)
            .collect::<Vec<_>>();
        let finished_at = SystemTime::now();
        for trace_id in trace_ids {
            if deadline.is_none_or(|deadline| Instant::now() >= deadline) {
                failures.push("global shutdown deadline exhausted".to_string());
                break;
            }
            if let Err(error) = self.stop_trace_collection(trace_runtime, trace_id) {
                failures.push(format!(
                    "{trace_id} collection: {}: {}",
                    error.code, error.message
                ));
                continue;
            }
            if let Err(error) =
                self.finalize_semantic_projection_for_trace(trace_runtime, trace_id, finished_at)
            {
                failures.push(format!("{trace_id}: {}: {}", error.code, error.message));
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(ControlError::new(
                "shutdown_semantic_finalization",
                failures.join("; "),
            ))
        }
    }

    fn drain_terminal_finalizations_for_shutdown(
        &mut self,
        trace_runtime: &mut TraceRuntime,
        timeout: Duration,
    ) -> Result<(), ControlError> {
        let started_at = Instant::now();
        let mut previous_pending_count = usize::MAX;
        // Shutdown owns one bounded global deadline. An already-empty scope
        // still finalizes exactly; a populated scope becomes an explicit
        // partial final sample instead of multiplying per-trace waits.
        self.finish_launch_exits(trace_runtime, true)?;
        self.drain_resource_finalizations_impl(trace_runtime, None)?;
        self.drain_v1_binding_finalizations(trace_runtime);
        self.resource_metrics.force_pending_finalizations_due();
        loop {
            if self.pending_terminal_finalizations.is_empty()
                && self.terminal_trace_count(trace_runtime) == 0
                && !self.resource_metrics.has_pending_v1_binding_finalizations()
            {
                return Ok(());
            }
            if started_at.elapsed() >= timeout {
                return self
                    .fail_shutdown_with_pending_finalizations(trace_runtime, started_at.elapsed());
            }
            self.drain_live_events_impl(trace_runtime)?;
            let pending_count = self.pending_terminal_finalizations.len();
            if pending_count == 0 && !self.resource_metrics.has_pending_v1_binding_finalizations() {
                return Ok(());
            }
            let elapsed = started_at.elapsed();
            if elapsed >= timeout {
                return self.fail_shutdown_with_pending_finalizations(trace_runtime, elapsed);
            }
            if pending_count < previous_pending_count {
                previous_pending_count = pending_count;
                continue;
            }
            previous_pending_count = pending_count;
            let remaining = timeout.saturating_sub(elapsed);
            let sleep_for = self.finalization_poll_interval.min(remaining);
            if sleep_for.is_zero() {
                std::thread::yield_now();
            } else {
                std::thread::sleep(sleep_for);
            }
        }
    }

    fn fail_shutdown_with_pending_finalizations(
        &mut self,
        trace_runtime: &mut TraceRuntime,
        elapsed: std::time::Duration,
    ) -> Result<(), ControlError> {
        let trace_ids = self
            .pending_terminal_finalizations
            .iter()
            .copied()
            .collect::<Vec<_>>();
        let trace_list = trace_ids
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let message = format!(
            "daemon shutdown left {} terminal trace(s) pending after {}ms: {}",
            trace_ids.len(),
            elapsed.as_millis(),
            trace_list
        );
        let mut trace_states = Vec::with_capacity(trace_ids.len());
        for trace_id in &trace_ids {
            trace_runtime.mark_degraded(*trace_id).map_err(|error| {
                ControlError::new(
                    "trace_finalization_shutdown_timeout",
                    format!("{message}; mark {trace_id} degraded failed: {error:?}"),
                )
            })?;
            trace_states.push(self.trace_state_record_for_persistence(trace_runtime, *trace_id)?);
        }
        let drafts = trace_ids
            .into_iter()
            .map(|trace_id| RuntimeDropDiagnosticDraft {
                trace_id: Some(trace_id),
                code: "trace_finalization_shutdown_timeout".to_string(),
                message: message.clone(),
            })
            .collect();
        self.persist_runtime_drop_diagnostics(trace_runtime, drafts, trace_states)
            .map_err(|error| {
                ControlError::new(
                    "trace_finalization_shutdown_timeout",
                    format!(
                        "{message}; persist timeout diagnostics failed: {}: {}",
                        error.code, error.message
                    ),
                )
            })?;
        Err(ControlError::new(
            "trace_finalization_shutdown_timeout",
            message,
        ))
    }

    pub(in crate::services) fn finalize_terminal_traces_impl(
        &mut self,
        trace_runtime: &mut TraceRuntime,
        deferred_resources: Vec<resource_profiling::ResourceCompletion>,
    ) -> Result<(), ControlError> {
        self.finish_launch_exits(trace_runtime, false)?;
        for finalization in deferred_resources {
            self.finish_resource_finalization(trace_runtime, finalization);
        }
        self.enqueue_terminal_finalizations_impl(trace_runtime);
        let result = self.progress_terminal_finalizations_impl(trace_runtime);
        self.progress_exit_settles_impl();
        result
    }

    fn enqueue_terminal_finalizations_impl(&mut self, trace_runtime: &TraceRuntime) {
        for trace in trace_runtime.list_trace_records() {
            if trace.lifecycle_state.is_terminal()
                && !self.finalized_terminal_traces.contains(&trace.trace_id)
            {
                self.queue_terminal_finalization(trace.trace_id);
            }
        }
    }

    fn enqueue_trace_finalization_if_terminal(
        &mut self,
        trace_runtime: &TraceRuntime,
        trace_id: TraceId,
    ) -> Result<(), ControlError> {
        let trace = trace_runtime
            .get_trace(trace_id)
            .map(|entry| &entry.trace)
            .ok_or_else(|| ControlError::new("terminal_trace", "trace not found"))?;
        if trace.lifecycle_state.is_terminal()
            && !self.finalized_terminal_traces.contains(&trace_id)
        {
            self.queue_terminal_finalization(trace_id);
        }
        Ok(())
    }

    fn queue_terminal_finalization(&mut self, trace_id: TraceId) {
        self.pending_terminal_finalizations.insert(trace_id);
        self.terminal_finalization_queued_at
            .entry(trace_id)
            .or_insert_with(Instant::now);
    }

    fn progress_terminal_finalizations_impl(
        &mut self,
        trace_runtime: &mut TraceRuntime,
    ) -> Result<(), ControlError> {
        let trace_ids = self
            .pending_terminal_finalizations
            .iter()
            .copied()
            .collect::<Vec<_>>();
        let mut finalized_this_cycle = 0_usize;

        for trace_id in trace_ids {
            if finalized_this_cycle >= self.finalization_traces_per_cycle {
                break;
            }
            if self.finalized_terminal_traces.contains(&trace_id) {
                self.pending_terminal_finalizations.remove(&trace_id);
                self.terminal_finalization_queued_at.remove(&trace_id);
                continue;
            }
            if !trace_is_terminal(trace_runtime, trace_id)? {
                self.pending_terminal_finalizations.remove(&trace_id);
                self.terminal_finalization_queued_at.remove(&trace_id);
                continue;
            }
            if self
                .terminal_finalization_queued_at
                .get(&trace_id)
                .is_some_and(|queued_at| queued_at.elapsed() < self.terminal_settle_delay)
            {
                continue;
            }
            if terminal_trace_has_open_memberships(trace_runtime, trace_id)? {
                if !self.resource_metrics.completed_managed_barrier(trace_id) {
                    continue;
                }
            }
            if !self.resource_metrics.resource_barrier_ready(trace_id) {
                continue;
            }
            if !self.resource_metrics.binding_barrier_ready(trace_id) {
                continue;
            }
            if !self.post_trace_coordinator.barrier_ready(trace_id) {
                let finished_at = terminal_trace_finished_at(trace_runtime, trace_id)?;
                self.stop_trace_collection(trace_runtime, trace_id)?;
                self.finalize_semantic_projection_for_trace(trace_runtime, trace_id, finished_at)?;
                self.post_trace_coordinator.mark_barrier_ready(trace_id);
            }
            let post_trace_instances = self.export_runtime.post_trace_instance_ids();
            let admission = self.post_trace_coordinator.admit_trace(
                trace_id,
                &post_trace_instances,
                &self.export_runtime,
                self.storage.as_mut(),
            )?;
            self.persist_post_trace_issues(admission.timeout_diagnostics)?;
            if !admission.all_admitted {
                continue;
            }
            // Admission only guarantees that every analyzer task reached its
            // plugin worker. Keep the trace finalization barrier in place until
            // all completions have been drained so post-trace host calls cannot
            // race with trace-runtime cleanup.
            if self
                .post_trace_coordinator
                .has_running_tasks_for_trace(trace_id)
            {
                continue;
            }
            self.idle_detection.finish_trace(trace_id);
            self.agent_executions.finish_trace(trace_id);
            self.application_protocol.forget_trace(trace_id);
            self.semantic_actions.forget_trace(trace_id);
            self.recording.forget_trace(trace_id);
            self.socket_payload_gate.forget_trace(trace_id);
            self.finalized_terminal_traces.insert(trace_id);
            self.pending_terminal_finalizations.remove(&trace_id);
            self.terminal_finalization_queued_at.remove(&trace_id);
            self.post_trace_coordinator.mark_trace_finalized(trace_id);
            warn_best_effort(
                self.network_control.forget_trace(trace_id),
                "network_control_forget_trace",
            );
            self.lsm_boundary_alerts
                .finish_trace(trace_id, &self.alert_ingress, trace_runtime);
            self.network_boundary_alerts
                .finish_trace(trace_id, &self.alert_ingress, trace_runtime);
            trace_runtime.forget_trace(trace_id);
            finalized_this_cycle += 1;
            self.log_diagnostic(
                DiagnosticLogLevel::Info,
                format_args!(
                    "trace_finalization completed trace_id={} post_trace_tasks={}",
                    trace_id,
                    post_trace_instances.len()
                ),
            );
        }
        Ok(())
    }

    /// Delivers the collector's complete stop result while Trace identity and
    /// semantic state are still available to consume it.
    fn stop_trace_collection(
        &mut self,
        trace_runtime: &mut TraceRuntime,
        trace_id: TraceId,
    ) -> Result<(), ControlError> {
        let tail = self
            .collector
            .stop_trace(trace_id)
            .map_err(|error| ControlError::new(error.stage, error.message))?;
        self.process_live_event_batch(trace_runtime, tail.observations)?;
        self.process_payload_segments_impl(trace_runtime, tail.payload_segments)?;
        self.process_payload_stream_closes_impl(trace_runtime, tail.payload_stream_closes)
    }

    pub(in crate::services) fn remove_root_impl(
        &mut self,
        trace_runtime: &mut TraceRuntime,
        trace_id: TraceId,
        removed_at: SystemTime,
    ) -> Result<(), ControlError> {
        let entry = trace_runtime
            .get_trace(trace_id)
            .ok_or_else(|| ControlError::new("track_remove", "trace not found"))?;
        let root_identity = entry.trace.root_process_identity;
        let root_host = self
            .processes
            .record(root_identity)
            .and_then(|record| record.host.as_ref())
            .ok_or_else(|| {
                ControlError::new("track_remove", "root process has no resolved host PID")
            })?;
        let root_host_pid = root_host.pid;

        // launch waits for the root before TrackRemove. If the collector
        // hasn't delivered its exit yet, keep the membership available for
        // queued forks and let the normal event drain finish the removal.
        let reaped = entry.launch_mode
            && entry.trace.lifecycle_state == TraceLifecycleState::Active
            && self.processes.process_is_gone(root_host);
        self.collector
            .stop_kernel_tracking_process(root_host_pid)
            .map_err(|error| ControlError::new(error.stage, error.message))?;
        if reaped && trace_runtime.has_capability(trace_id, &Capability::ProcLifecycle) {
            self.pending_launch_exits
                .entry(trace_id)
                .or_insert_with(|| (Instant::now(), removed_at));
        } else {
            self.finish_root_removal(trace_runtime, trace_id, removed_at, reaped)?;
        }
        self.pending_tool_names.remove(&trace_id);
        let finalization_state = if self.pending_launch_exits.contains_key(&trace_id) {
            "waiting_for_exit"
        } else if self.pending_terminal_finalizations.contains(&trace_id) {
            "queued"
        } else {
            "not_terminal"
        };
        self.log_diagnostic(
            DiagnosticLogLevel::Info,
            format_args!(
                "agent_launch root_removed trace_id={} process_id={} host_pid={} finalization={}",
                trace_id, root_identity, root_host_pid, finalization_state
            ),
        );
        Ok(())
    }

    fn finish_launch_exits(
        &mut self,
        trace_runtime: &mut TraceRuntime,
        shutdown: bool,
    ) -> Result<(), ControlError> {
        // Prefer the kernel event. Reconcile a lost event after the existing
        // finalization grace period, or when shutdown cannot wait for it.
        let ready = self
            .pending_launch_exits
            .iter()
            .filter_map(|(&id, &(queued_at, removed_at))| {
                let waiting = trace_runtime
                    .trace_record(id)
                    .is_some_and(|trace| trace.lifecycle_state == TraceLifecycleState::Active);
                (shutdown || !waiting || queued_at.elapsed() >= self.terminal_settle_delay)
                    .then_some((id, removed_at))
            })
            .collect::<Vec<_>>();
        for (trace_id, removed_at) in ready {
            self.finish_root_removal(trace_runtime, trace_id, removed_at, true)?;
            self.pending_launch_exits.remove(&trace_id);
        }
        Ok(())
    }

    fn finish_root_removal(
        &mut self,
        trace_runtime: &mut TraceRuntime,
        trace_id: TraceId,
        removed_at: SystemTime,
        reaped: bool,
    ) -> Result<(), ControlError> {
        let trace = trace_runtime
            .trace_record(trace_id)
            .ok_or_else(|| ControlError::new("track_remove", "trace not found"))?;
        let lifecycle_before = trace.lifecycle_state;
        let root_identity = trace.root_process_identity;
        if reaped && lifecycle_before == TraceLifecycleState::Active {
            trace_runtime
                .mark_process_exited(
                    trace_id,
                    &root_identity,
                    ExitStatus {
                        code: None,
                        observed_at: removed_at,
                        source: Some(ExitObservationSource::Reconciled),
                    },
                )
                .map_err(|error| ControlError::new("track_remove", format!("{error:?}")))?;
            self.processes.mark_exited(root_identity);
        }
        trace_runtime
            .track_remove_root(RootRemovalRequest {
                trace_id,
                removed_at,
            })
            .map_err(|error| ControlError::new("track_remove", format!("{:?}", error)))?;
        let membership_ids = std::collections::BTreeSet::from([root_identity]);
        if trace_runtime
            .get_trace(trace_id)
            .is_some_and(|entry| entry.trace.lifecycle_state != lifecycle_before)
        {
            self.persist_trace_state_with_memberships(trace_runtime, trace_id, &membership_ids)?;
        } else {
            self.persist_memberships(trace_runtime, trace_id, &membership_ids)?;
        }
        self.enqueue_trace_finalization_if_terminal(trace_runtime, trace_id)?;
        Ok(())
    }
}

fn trace_is_terminal(
    trace_runtime: &TraceRuntime,
    trace_id: TraceId,
) -> Result<bool, ControlError> {
    trace_runtime
        .get_trace(trace_id)
        .map(|entry| entry.trace.lifecycle_state.is_terminal())
        .ok_or_else(|| ControlError::new("terminal_trace", "trace not found"))
}

fn terminal_trace_has_open_memberships(
    trace_runtime: &TraceRuntime,
    trace_id: TraceId,
) -> Result<bool, ControlError> {
    trace_runtime
        .trace_record(trace_id)
        .ok_or_else(|| ControlError::new("terminal_trace", "trace not found"))?;
    Ok(trace_runtime
        .capturable_processes(trace_id)
        .next()
        .is_some())
}

fn terminal_trace_finished_at(
    trace_runtime: &TraceRuntime,
    trace_id: TraceId,
) -> Result<SystemTime, ControlError> {
    let trace = trace_runtime
        .get_trace(trace_id)
        .map(|entry| &entry.trace)
        .ok_or_else(|| ControlError::new("terminal_trace", "trace not found"))?;
    match trace.lifecycle_state {
        TraceLifecycleState::Completed => trace.timings.completed_at.ok_or_else(|| {
            ControlError::new("terminal_trace", "completed trace missing completed_at")
        }),
        TraceLifecycleState::Exited => trace
            .timings
            .exited_at
            .ok_or_else(|| ControlError::new("terminal_trace", "exited trace missing exited_at")),
        TraceLifecycleState::Failed => trace
            .timings
            .failed_at
            .ok_or_else(|| ControlError::new("terminal_trace", "failed trace missing failed_at")),
        _ => Err(ControlError::new("terminal_trace", "trace is not terminal")),
    }
}
