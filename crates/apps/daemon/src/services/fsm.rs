//! Optional background FSM model builder.
//!
//! The service owns a dedicated read-only storage connection and writes the
//! model to a separate SQLite database. It is not part of the recording path.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use config_core::daemon::{FsmConfig, FsmRebuildPolicy};
use control_contract::reply::FsmRebuildState;
use fsm_monitor::{
    ActionView, EXTRACTOR_VERSION, FsmTrainer, SourceSignature, TraceReport, combine_hash,
    evaluate_trace, fnv1a_bytes, fnv1a_u64,
};
use fsm_sqlite::{FsmBuildState, FsmBuildStatus, FsmSqliteStore};
use model_core::ids::TraceName;
use model_core::trace::TraceRecord;
use storage_contracts::StorageConfig;
use storage_core::{ActionSummary, StorageBackend, StorageOpenMode, TraceFilter};
use storage_factory::open_storage_backend;

pub struct FsmService {
    config: FsmConfig,
    storage: StorageConfig,
    building: AtomicBool,
    cancel: Mutex<Arc<AtomicBool>>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl FsmService {
    /// Create the service when FSM is enabled. Configuration/storage errors
    /// are logged and leave the daemon running.
    pub fn start(config: FsmConfig, storage: StorageConfig) -> Option<Arc<Self>> {
        if !config.enabled {
            return None;
        }
        if let Err(error) = config.validate() {
            tracing::warn!(error = %error, "fsm service disabled: invalid configuration");
            return None;
        }
        let service = Arc::new(Self {
            config,
            storage,
            building: AtomicBool::new(false),
            cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            handle: Mutex::new(None),
        });
        service.startup();
        Some(service)
    }

    /// Trigger a forced rebuild, ignoring the stored source signature.
    pub fn request_rebuild(self: &Arc<Self>) -> Result<FsmRebuildState, String> {
        if !self.spawn_build(None) {
            return Ok(FsmRebuildState::AlreadyBuilding);
        }
        Ok(FsmRebuildState::Accepted)
    }

    pub fn is_enabled(&self) -> bool {
        self.config.enabled
    }

    /// Cancel an in-flight build and wait briefly for the worker to stop.
    pub fn shutdown(&self) {
        self.cancel
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .store(true, Ordering::SeqCst);
        let handle = self
            .handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        let Some(handle) = handle else {
            return;
        };
        let (sender, receiver) = std::sync::mpsc::channel();
        let _ = thread::Builder::new()
            .name("actrail-fsm-join".to_string())
            .spawn(move || {
                let _ = handle.join();
                let _ = sender.send(());
            });
        if receiver.recv_timeout(Duration::from_secs(5)).is_err() {
            tracing::warn!("fsm build did not stop within the shutdown timeout");
        }
    }

    fn startup(self: &Arc<Self>) {
        let store = match FsmSqliteStore::open(&self.config.db_path) {
            Ok(store) => store,
            Err(error) => {
                tracing::error!(error = %error, "fsm model store unavailable");
                return;
            }
        };
        let stored_signature = store.load_active_signature_json().ok().flatten();
        let status = store.read_status().ok().flatten();

        let (signature, traces) = match compute_signature(&self.config, &self.storage) {
            Ok(value) => value,
            Err(error) => {
                self.record_error(format!("fsm source scan failed: {error}"));
                return;
            }
        };

        if self.config.rebuild_policy == FsmRebuildPolicy::OnChange
            && status
                .as_ref()
                .is_some_and(|status| status.state == FsmBuildState::Ready)
            && stored_signature.as_deref() == Some(signature_json(&signature).as_str())
        {
            let now = now_ns();
            let reused = FsmBuildStatus {
                state: FsmBuildState::Ready,
                reused: true,
                checked_at_ns: Some(now),
                started_at_ns: None,
                finished_at_ns: None,
                traces_done: signature.trace_count,
                traces_total: signature.trace_count,
                model_id: store.active_model_id().ok().flatten(),
                error: None,
                updated_at_ns: now,
            };
            if let Err(error) = store.write_status(&reused) {
                tracing::warn!(error = %error, "fsm reuse status write failed");
            }
            tracing::info!(traces = signature.trace_count, "fsm model up to date");
            return;
        }

        self.spawn_build(Some((signature, traces)));
    }

    fn spawn_build(
        self: &Arc<Self>,
        prepared: Option<(SourceSignature, Vec<TraceRecord>)>,
    ) -> bool {
        if self.building.swap(true, Ordering::SeqCst) {
            return false;
        }
        self.reap_finished_worker();

        let cancel = Arc::new(AtomicBool::new(false));
        *self
            .cancel
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Arc::clone(&cancel);

        let now = now_ns();
        let traces_total = prepared
            .as_ref()
            .map(|(_, traces)| traces.len() as u64)
            .unwrap_or(0);
        let building = FsmBuildStatus {
            state: FsmBuildState::Building,
            reused: false,
            checked_at_ns: None,
            started_at_ns: Some(now),
            finished_at_ns: None,
            traces_done: 0,
            traces_total,
            model_id: None,
            error: None,
            updated_at_ns: now,
        };
        if let Err(error) = self.write_status(&building) {
            tracing::error!(error = %error, "fsm build status write failed");
            self.building.store(false, Ordering::SeqCst);
            return false;
        }

        let service = Arc::clone(self);
        let config = self.config.clone();
        let storage = self.storage.clone();
        let spawned = thread::Builder::new()
            .name("actrail-fsm".to_string())
            .spawn(move || {
                if let Err(error) = service.build_worker(&config, &storage, &cancel, prepared) {
                    service.record_error(error);
                }
                service.building.store(false, Ordering::SeqCst);
            });
        match spawned {
            Ok(handle) => {
                *self
                    .handle
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(handle);
                true
            }
            Err(error) => {
                tracing::error!(error = %error, "fsm build thread spawn failed");
                self.record_error(format!("spawn failed: {error}"));
                self.building.store(false, Ordering::SeqCst);
                false
            }
        }
    }

    fn reap_finished_worker(&self) {
        let mut guard = self
            .handle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(handle) = guard.take() {
            if handle.is_finished() {
                let _ = handle.join();
            } else {
                *guard = Some(handle);
            }
        }
    }

    fn build_worker(
        &self,
        config: &FsmConfig,
        storage: &StorageConfig,
        cancel: &AtomicBool,
        prepared: Option<(SourceSignature, Vec<TraceRecord>)>,
    ) -> Result<(), String> {
        let (signature, traces) = match prepared {
            Some(value) => value,
            None => compute_signature(config, storage)?,
        };
        let mut store = FsmSqliteStore::open(&config.db_path).map_err(|error| error.to_string())?;
        let backend = open_storage_backend(storage, StorageOpenMode::ReadOnly)
            .map_err(|error| format!("{}: {}", error.stage, error.message))?;

        let now = now_ns();
        let mut status = FsmBuildStatus {
            state: FsmBuildState::Building,
            reused: false,
            checked_at_ns: None,
            started_at_ns: Some(now),
            finished_at_ns: None,
            traces_done: 0,
            traces_total: traces.len() as u64,
            model_id: None,
            error: None,
            updated_at_ns: now,
        };
        store
            .write_status(&status)
            .map_err(|error| error.to_string())?;

        let mut trainer = FsmTrainer::new(config.model_options());
        let mut trace_counts = Vec::with_capacity(traces.len());
        for (index, trace) in traces.iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                return Ok(());
            }
            let summaries = backend
                .list_action_summaries(trace.trace_id)
                .map_err(|error| format!("{}: {}", error.stage, error.message))?;
            let views = action_views(&summaries);
            trainer.observe_trace(&views);
            trace_counts.push((trace.trace_id.get(), views.len()));

            if (index + 1) % config.progress_update_every == 0 {
                status.traces_done = (index + 1) as u64;
                status.updated_at_ns = now_ns();
                store
                    .write_status(&status)
                    .map_err(|error| error.to_string())?;
            }
        }

        let model = trainer.finish();
        let stats_json = compute_stats(config, &model, &traces, backend.as_ref(), cancel)?;
        let finished = now_ns();
        let ready = FsmBuildStatus {
            state: FsmBuildState::Ready,
            reused: false,
            checked_at_ns: Some(finished),
            started_at_ns: status.started_at_ns,
            finished_at_ns: Some(finished),
            traces_done: traces.len() as u64,
            traces_total: traces.len() as u64,
            model_id: None,
            error: None,
            updated_at_ns: finished,
        };
        let signature_json = signature_json(&signature);
        let model_id = store
            .save_build_result(
                &model,
                &trace_counts,
                Some(&stats_json),
                Some(&signature_json),
                Some(&ready),
            )
            .map_err(|error| error.to_string())?;
        tracing::info!(
            model_id,
            traces = traces.len(),
            steps = model.symbol_counts.iter().sum::<u64>(),
            "fsm model built"
        );
        Ok(())
    }

    fn write_status(&self, status: &FsmBuildStatus) -> Result<(), String> {
        let store =
            FsmSqliteStore::open(&self.config.db_path).map_err(|error| error.to_string())?;
        store
            .write_status(status)
            .map_err(|error| error.to_string())
    }

    fn record_error(&self, message: String) {
        tracing::error!(error = %message, "fsm build failed");
        let now = now_ns();
        let status = FsmBuildStatus {
            state: FsmBuildState::Error,
            reused: false,
            checked_at_ns: None,
            started_at_ns: None,
            finished_at_ns: Some(now),
            traces_done: 0,
            traces_total: 0,
            model_id: None,
            error: Some(message),
            updated_at_ns: now,
        };
        if let Err(error) = self.write_status(&status) {
            tracing::error!(error = %error, "fsm error status write failed");
        }
    }
}

fn compute_signature(
    config: &FsmConfig,
    storage: &StorageConfig,
) -> Result<(SourceSignature, Vec<TraceRecord>), String> {
    let backend = open_storage_backend(storage, StorageOpenMode::ReadOnly)
        .map_err(|error| format!("{}: {}", error.stage, error.message))?;
    let mut filter = TraceFilter::default();
    for name in &config.trace_names {
        filter.names.insert(TraceName::new(name));
    }
    let mut traces = backend
        .list_traces(&filter)
        .map_err(|error| format!("{}: {}", error.stage, error.message))?;
    if !config.include_active_traces {
        traces.retain(|trace| trace.lifecycle_state.is_terminal());
    }
    traces.sort_by_key(|trace| trace.trace_id.get());

    let mut trace_ids_hash = 0u64;
    let mut terminal_meta_hash = 0u64;
    for trace in &traces {
        let trace_id = trace.trace_id.get();
        trace_ids_hash = combine_hash(trace_ids_hash, fnv1a_u64(trace_id));
        terminal_meta_hash = combine_hash(terminal_meta_hash, fnv1a_u64(trace_id));
        terminal_meta_hash = combine_hash(
            terminal_meta_hash,
            fnv1a_bytes(trace.lifecycle_state.as_storage_str().as_bytes()),
        );
        terminal_meta_hash = combine_hash(
            terminal_meta_hash,
            fnv1a_bytes(format!("{:?}", trace.health).as_bytes()),
        );
        for timestamp in [
            trace.timings.completed_at,
            trace.timings.exited_at,
            trace.timings.failed_at,
        ] {
            terminal_meta_hash = combine_hash(
                terminal_meta_hash,
                timestamp.map(system_time_ns).unwrap_or(0),
            );
        }
    }

    let signature = SourceSignature {
        storage_id: storage
            .path()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "noop".to_string()),
        extractor_version: EXTRACTOR_VERSION,
        config_hash: config_hash(config),
        trace_count: traces.len() as u64,
        trace_ids_hash,
        terminal_meta_hash,
    };
    Ok((signature, traces))
}

fn config_hash(config: &FsmConfig) -> u64 {
    let mut hash = fnv1a_bytes(config.granularity.as_str().as_bytes());
    for pattern in &config.include_kinds {
        hash = combine_hash(hash, fnv1a_bytes(pattern.as_bytes()));
    }
    for pattern in &config.exclude_kinds {
        hash = combine_hash(hash, fnv1a_bytes(pattern.as_bytes()));
    }
    for pattern in &config.exclude_categories {
        hash = combine_hash(hash, fnv1a_bytes(pattern.as_bytes()));
    }
    hash = combine_hash(hash, if config.filter_rare { 1 } else { 0 });
    hash = combine_hash(hash, if config.drop_exec_failures { 1 } else { 0 });
    hash = combine_hash(hash, config.max_symbol_chars as u64);
    for name in &config.trace_names {
        hash = combine_hash(hash, fnv1a_bytes(name.as_bytes()));
    }
    hash = combine_hash(hash, if config.include_active_traces { 1 } else { 0 });
    hash = combine_hash(hash, config.metrics_sample_traces as u64);
    hash = combine_hash(hash, fnv1a_bytes(config.rebuild_policy.as_str().as_bytes()));
    hash
}

fn compute_stats(
    config: &FsmConfig,
    model: &fsm_monitor::FsmModel,
    traces: &[TraceRecord],
    backend: &dyn StorageBackend,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let sample = if config.metrics_sample_traces == 0 {
        traces
    } else {
        &traces[..traces.len().min(config.metrics_sample_traces)]
    };
    let mut reports: Vec<(&TraceRecord, TraceReport)> = Vec::with_capacity(sample.len());
    for trace in sample {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let summaries = backend
            .list_action_summaries(trace.trace_id)
            .map_err(|error| format!("{}: {}", error.stage, error.message))?;
        let views = action_views(&summaries);
        reports.push((trace, evaluate_trace(model, &views)));
    }

    let corpus_fitness = mean(reports.iter().map(|(_, report)| report.fitness));
    let mean_trace_ce_bits = mean(reports.iter().map(|(_, report)| report.trace_ce_bits));
    let mut ce_bits: Vec<f64> = reports
        .iter()
        .map(|(_, report)| report.trace_ce_bits)
        .collect();
    ce_bits.sort_by(|left, right| left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal));
    let max_surprise_bits = reports
        .iter()
        .map(|(_, report)| report.max_surprise_bits)
        .fold(0.0f64, f64::max);
    let total_steps: u64 = reports.iter().map(|(_, report)| report.steps as u64).sum();
    let high_surprise_steps: u64 = reports
        .iter()
        .map(|(_, report)| report.high_surprise_steps as u64)
        .sum();
    let high_surprise_rate = if total_steps == 0 {
        0.0
    } else {
        high_surprise_steps as f64 / total_steps as f64
    };
    let mean_self_loop_rate = mean(reports.iter().map(|(_, report)| report.self_loop_rate));
    let mut cycle_rates: Vec<f64> = reports
        .iter()
        .map(|(_, report)| report.final_cycle_rate)
        .collect();
    cycle_rates.sort_by(|left, right| left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal));

    let mut loop_candidates: Vec<serde_json::Value> = reports
        .iter()
        .filter(|(_, report)| report.steps >= 20)
        .map(|(trace, report)| (trace, *report))
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(trace, report)| {
            serde_json::json!({
                "trace_id": trace.trace_id.get(),
                "name": trace.display_name.to_string(),
                "steps": report.steps,
                "fitness": report.fitness,
                "unique_states": report.unique_states,
                "cycle_rate": report.final_cycle_rate,
                "trace_ce_bits": report.trace_ce_bits,
                "max_surprise_bits": report.max_surprise_bits,
                "self_loop_rate": report.self_loop_rate,
                "error_actions": report.error_actions,
            })
        })
        .collect();
    loop_candidates.sort_by(|left, right| {
        let left = left["cycle_rate"].as_f64().unwrap_or(0.0);
        let right = right["cycle_rate"].as_f64().unwrap_or(0.0);
        right
            .partial_cmp(&left)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    loop_candidates.truncate(20);

    let mut top_transitions: Vec<serde_json::Value> = Vec::new();
    for (source, outgoing) in model.transitions.iter().enumerate() {
        let total = model.outgoing_total(source as u32);
        for transition in outgoing {
            top_transitions.push(serde_json::json!({
                "source": model.state_name(source as u32),
                "symbol": model.symbol_name(transition.symbol),
                "count": transition.count,
                "probability": if total == 0 { 0.0 } else { transition.count as f64 / total as f64 },
            }));
        }
    }
    top_transitions.sort_by(|left, right| {
        let left = left["count"].as_u64().unwrap_or(0);
        let right = right["count"].as_u64().unwrap_or(0);
        right.cmp(&left)
    });
    top_transitions.truncate(20);

    let mut top_surprises: Vec<serde_json::Value> = reports
        .iter()
        .map(|(trace, report)| {
            serde_json::json!({
                "trace_id": trace.trace_id.get(),
                "name": trace.display_name.to_string(),
                "max_surprise_bits": report.max_surprise_bits,
            })
        })
        .collect();
    top_surprises.sort_by(|left, right| {
        let left = left["max_surprise_bits"].as_f64().unwrap_or(0.0);
        let right = right["max_surprise_bits"].as_f64().unwrap_or(0.0);
        right
            .partial_cmp(&left)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    top_surprises.truncate(20);

    serde_json::to_string(&serde_json::json!({
        "corpus_fitness": corpus_fitness,
        "mean_cycle_rate": mean(reports.iter().map(|(_, report)| report.final_cycle_rate)),
        "p75_cycle_rate": percentile(&cycle_rates, 0.75),
        "p90_cycle_rate": percentile(&cycle_rates, 0.90),
        "mean_trace_ce_bits": mean_trace_ce_bits,
        "p90_trace_ce_bits": percentile(&ce_bits, 0.90),
        "max_surprise_bits": max_surprise_bits,
        "high_surprise_rate": high_surprise_rate,
        "mean_self_loop_rate": mean_self_loop_rate,
        "loop_candidates": loop_candidates,
        "top_transitions": top_transitions,
        "top_surprises": top_surprises,
    }))
    .map_err(|error| error.to_string())
}

fn action_views(summaries: &[ActionSummary]) -> Vec<ActionView<'_>> {
    summaries
        .iter()
        .map(|summary| ActionView {
            action_id: &summary.action_id,
            kind: summary.kind,
            title: &summary.title,
            status: summary.status,
            start_time: summary.start_time,
        })
        .collect()
}

fn signature_json(signature: &SourceSignature) -> String {
    signature.to_json().unwrap_or_default()
}

fn now_ns() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
}

fn system_time_ns(value: SystemTime) -> u64 {
    value
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
}

fn mean(values: impl Iterator<Item = f64>) -> f64 {
    let mut total = 0.0;
    let mut count = 0usize;
    for value in values {
        total += value;
        count += 1;
    }
    if count == 0 {
        0.0
    } else {
        total / count as f64
    }
}

fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * fraction).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn builds_an_empty_model_and_reuses_it_on_the_next_start() {
        let directory = tempfile::tempdir().unwrap();
        let storage_path = directory.path().join("actrail.sqlite");
        let fsm_path = directory.path().join("fsm.sqlite");
        {
            let storage = StorageConfig::sqlite_path(&storage_path);
            let _ = open_storage_backend(&storage, StorageOpenMode::ReadWrite).unwrap();
        }
        let config = FsmConfig {
            enabled: true,
            db_path: fsm_path.clone(),
            ..FsmConfig::default()
        };
        let storage = StorageConfig::sqlite_path(&storage_path);

        let service = FsmService::start(config.clone(), storage.clone()).unwrap();
        wait_until_ready(&fsm_path);
        service.shutdown();
        let status = read_status(&fsm_path);
        assert_eq!(status.state, FsmBuildState::Ready);
        assert!(!status.reused);
        assert_eq!(status.traces_total, 0);

        let service = FsmService::start(config, storage).unwrap();
        let status = read_status(&fsm_path);
        assert_eq!(status.state, FsmBuildState::Ready);
        assert!(status.reused);
        service.shutdown();
    }

    fn read_status(path: &std::path::Path) -> FsmBuildStatus {
        let store = FsmSqliteStore::open_read_only(path).unwrap().unwrap();
        store.read_status().unwrap().unwrap()
    }

    fn wait_until_ready(path: &std::path::Path) {
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if path.is_file()
                && let Ok(Some(store)) = FsmSqliteStore::open_read_only(path)
                && let Ok(Some(status)) = store.read_status()
            {
                match status.state {
                    FsmBuildState::Ready => return,
                    FsmBuildState::Error => panic!("fsm build failed: {:?}", status.error),
                    FsmBuildState::Building => {}
                }
            }
            if Instant::now() >= deadline {
                panic!("fsm build did not finish in time");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}
