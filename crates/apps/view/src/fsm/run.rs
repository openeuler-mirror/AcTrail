//! On-demand `actrailviewer fsm` commands.
//!
//! Everything here reads the observation store and the dedicated model store
//! on demand. Nothing is wired into the daemon recording path.

use std::sync::Arc;

use config_core::daemon::OperatorConfig;
use fsm_monitor::{
    ActionView, FsmFinding, FsmModel, FsmMonitor, FsmMonitorConfig, FsmTrainer, Granularity, INIT,
    ModelOptions, TOOL_CALL_UNIT, TraceReport, evaluate_trace,
};
use fsm_sqlite::{FsmBuildState, FsmBuildStatus, FsmSqliteStore};
use model_core::ids::{TraceId, TraceName};
use model_core::trace::TraceRecord;
use storage_contracts::StorageConfig;
use storage_core::{ActionSummary, StorageBackend, StorageOpenMode, TraceFilter};
use storage_factory::open_storage_backend;

use super::args::{FsmCommand, FsmInvocation, MonitorArgs, PredictArgs, ReportArgs, TrainArgs};
use crate::command::OutputFormat;
use crate::table::Table;

pub fn run_fsm(invocation: FsmInvocation) -> Result<String, String> {
    match &invocation.command {
        FsmCommand::Train(args) => run_train(&invocation, args),
        FsmCommand::Show(_) => run_show(&invocation),
        FsmCommand::Predict(args) => run_predict(&invocation, args),
        FsmCommand::Monitor(args) => run_monitor(&invocation, args),
        FsmCommand::Report(args) => run_report(&invocation, args),
    }
}

fn run_train(invocation: &FsmInvocation, args: &TrainArgs) -> Result<String, String> {
    let granularity = Granularity::parse(&args.granularity)
        .ok_or_else(|| format!("unknown granularity {}", args.granularity))?;
    let options = ModelOptions {
        granularity,
        include_kinds: args.include_kinds.clone(),
        exclude_kinds: args.exclude_kinds.clone(),
        exclude_categories: args.exclude_categories.clone(),
        filter_rare: !args.no_filter_rare,
        drop_exec_failures: !args.keep_exec_failures,
        max_symbol_chars: args.max_symbol_chars.max(1),
        ..ModelOptions::default()
    };

    let storage = open_trace_storage(invocation)?;
    let filter = trace_filter(&args.trace_names, &args.trace_ids);
    let traces = storage
        .list_traces(&filter)
        .map_err(|error| format!("list traces failed: {}: {}", error.stage, error.message))?;
    if traces.is_empty() {
        return Err("no traces matched the selection".to_string());
    }

    let mut trainer = FsmTrainer::new(options);
    let mut used = Vec::new();
    for trace in &traces {
        let summaries = storage
            .list_action_summaries(trace.trace_id)
            .map_err(|error| format!("list actions failed: {}: {}", error.stage, error.message))?;
        if summaries.is_empty() {
            continue;
        }
        let action_views = action_views(&summaries);
        trainer.observe_trace(&action_views);
        used.push((trace.trace_id.get(), action_views.len()));
    }
    if used.is_empty() {
        return Err("no traces with semantic actions were found".to_string());
    }

    let model = trainer.finish();
    let stats_json = compute_stats_json(&model, &traces, storage.as_ref())?;
    let mut store = fsm_store(invocation)?;
    let status = FsmBuildStatus {
        state: FsmBuildState::Ready,
        reused: false,
        checked_at_ns: Some(model.created_at_unix_nanos),
        started_at_ns: None,
        finished_at_ns: Some(model.created_at_unix_nanos),
        traces_done: used.len() as u64,
        traces_total: used.len() as u64,
        model_id: None,
        error: None,
        updated_at_ns: model.created_at_unix_nanos,
    };
    let model_id = store
        .save_build_result(&model, &used, Some(&stats_json), None, Some(&status))
        .map_err(|error| error.to_string())?;

    match invocation.output_format {
        OutputFormat::Table => Ok(render_train_table(&model, model_id, invocation)),
        OutputFormat::Json => serde_json::to_string_pretty(&serde_json::json!({
            "model_id": model_id,
            "fsm_db": invocation.fsm_db,
            "trace_count": model.trace_count,
            "steps": model.symbol_counts.iter().sum::<u64>(),
            "alphabet_size": model.alphabet.len(),
            "state_count": model.state_count(),
            "transition_count": model.transitions.iter().map(Vec::len).sum::<usize>(),
            "rare_dropped": model.rare_dropped.len(),
            "granularity": model.options.granularity.as_str(),
            "unit": TOOL_CALL_UNIT,
        }))
        .map_err(|error| error.to_string()),
    }
}

fn run_show(invocation: &FsmInvocation) -> Result<String, String> {
    let model = load_model(invocation)?;
    match invocation.output_format {
        OutputFormat::Table => {
            let mut table = Table::new(&[
                "MODEL",
                "TRACES",
                "STEPS",
                "ALPHABET",
                "STATES",
                "TRANSITIONS",
                "DROPPED",
                "GRANULARITY",
            ]);
            table.push(vec![
                fsm_store(invocation)?
                    .active_model_id()
                    .map_err(|error| error.to_string())?
                    .unwrap_or(0)
                    .to_string(),
                model.trace_count.to_string(),
                model.symbol_counts.iter().sum::<u64>().to_string(),
                model.alphabet.len().to_string(),
                model.state_count().to_string(),
                model
                    .transitions
                    .iter()
                    .map(Vec::len)
                    .sum::<usize>()
                    .to_string(),
                model.rare_dropped.len().to_string(),
                model.options.granularity.as_str().to_string(),
            ]);
            let mut output = table.render();
            output.push_str("\nalphabet: ");
            output.push_str(&model.alphabet.join(", "));
            output.push_str(&format!(
                "\nmonitor: cycle_rate > {:.2}, min_unique = {}, warmup = {}, surprise_bits >= {:.2}",
                model.monitor.cycle_threshold,
                model.monitor.min_unique_states,
                model.monitor.warmup_steps,
                model.monitor.surprise_threshold_bits,
            ));
            Ok(output)
        }
        OutputFormat::Json => {
            let transitions: Vec<_> = {
                let mut transitions = Vec::new();
                for (source, outgoing) in model.transitions.iter().enumerate() {
                    for transition in outgoing {
                        transitions.push(serde_json::json!({
                            "source": model.state_name(source as u32),
                            "symbol": model.symbol_name(transition.symbol),
                            "count": transition.count,
                        }));
                    }
                }
                transitions
            };
            let rare_dropped: Vec<_> = model
                .rare_dropped
                .iter()
                .map(|transition| {
                    serde_json::json!({
                        "source": model.state_name(transition.source),
                        "symbol": model.symbol_name(transition.symbol),
                        "count": transition.count,
                    })
                })
                .collect();
            serde_json::to_string_pretty(&serde_json::json!({
                "model_id": fsm_store(invocation)?.active_model_id().map_err(|error| error.to_string())?,
                "created_at_unix_nanos": model.created_at_unix_nanos,
                "options": model.options,
                "monitor": model.monitor,
                "trace_count": model.trace_count,
                "alphabet": model.alphabet,
                "symbol_counts": model.symbol_counts,
                "transitions": transitions,
                "rare_dropped": rare_dropped,
            }))
            .map_err(|error| error.to_string())
        }
    }
}

fn run_predict(invocation: &FsmInvocation, args: &PredictArgs) -> Result<String, String> {
    let model = load_model(invocation)?;
    let mut symbols = Vec::new();
    for name in args
        .prefix
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        let Some(symbol) = model.symbol_id(name) else {
            return Err(format!(
                "unknown symbol {name:?}; known symbols: {}",
                model.alphabet.join(", ")
            ));
        };
        symbols.push(symbol);
    }

    let mut state = INIT;
    let mut consumed = 0usize;
    for symbol in &symbols {
        match model.step(state, *symbol) {
            Some(next) => {
                state = next;
                consumed += 1;
            }
            None => break,
        }
    }
    let top_k = args.top_k.max(1);
    let predictions = model
        .next_distribution(state, model.options.alpha)
        .into_iter()
        .take(top_k)
        .collect::<Vec<_>>();

    match invocation.output_format {
        OutputFormat::Table => {
            let mut table = Table::new(&["RANK", "SYMBOL", "PROBABILITY"]);
            for (rank, (symbol, probability)) in predictions.iter().enumerate() {
                table.push(vec![
                    (rank + 1).to_string(),
                    model.symbol_name(*symbol).unwrap_or("?").to_string(),
                    format!("{probability:.4}"),
                ]);
            }
            let mut output = format!(
                "prefix symbols: {} (consumed {}/{})\ncurrent state: {}\n",
                symbols.len(),
                consumed,
                symbols.len(),
                model.state_name(state)
            );
            output.push_str(&table.render());
            Ok(output)
        }
        OutputFormat::Json => serde_json::to_string_pretty(&serde_json::json!({
            "prefix_length": symbols.len(),
            "consumed": consumed,
            "current_state": model.state_name(state),
            "predictions": predictions
                .iter()
                .map(|(symbol, probability)| serde_json::json!({
                    "symbol": model.symbol_name(*symbol),
                    "probability": probability,
                }))
                .collect::<Vec<_>>(),
        }))
        .map_err(|error| error.to_string()),
    }
}

fn run_monitor(invocation: &FsmInvocation, args: &MonitorArgs) -> Result<String, String> {
    let model = Arc::new(load_model(invocation)?);
    let storage = open_trace_storage(invocation)?;
    let trace_id = TraceId::new(args.trace_id);
    let summaries = storage
        .list_action_summaries(trace_id)
        .map_err(|error| format!("list actions failed: {}: {}", error.stage, error.message))?;
    if summaries.is_empty() {
        return Err(format!("trace {} has no semantic actions", args.trace_id));
    }
    let action_views = action_views(&summaries);
    let mut monitor = FsmMonitor::new(model.clone(), FsmMonitorConfig::default());
    let mut findings = monitor.observe(trace_id, &action_views);
    findings.extend(monitor.finish_trace(trace_id));

    match invocation.output_format {
        OutputFormat::Table => {
            let mut table = Table::new(&[
                "STEP",
                "KIND",
                "SYMBOL",
                "STATE",
                "CYCLE_RATE",
                "UNIQUE",
                "BITS",
            ]);
            for finding in &findings {
                table.push(finding_row(&model, finding));
            }
            let mut output = format!(
                "trace {}: {} actions, {} findings\n",
                args.trace_id,
                action_views.len(),
                findings.len()
            );
            if table.is_empty() {
                output.push_str("no findings");
            } else {
                output.push_str(&table.render());
            }
            Ok(output)
        }
        OutputFormat::Json => serde_json::to_string_pretty(&serde_json::json!({
            "trace_id": args.trace_id,
            "actions": action_views.len(),
            "findings": findings
                .iter()
                .map(|finding| finding_json(&model, finding))
                .collect::<Vec<_>>(),
        }))
        .map_err(|error| error.to_string()),
    }
}

fn run_report(invocation: &FsmInvocation, args: &ReportArgs) -> Result<String, String> {
    let model = load_model(invocation)?;
    let storage = open_trace_storage(invocation)?;
    let filter = trace_filter(&args.trace_names, &args.trace_ids);
    let mut traces = storage
        .list_traces(&filter)
        .map_err(|error| format!("list traces failed: {}: {}", error.stage, error.message))?;
    if let Some(limit) = args.limit {
        traces.truncate(limit);
    }
    if traces.is_empty() {
        return Err("no traces matched the selection".to_string());
    }

    struct Row {
        trace_id: u64,
        name: String,
        report: TraceReport,
    }
    let mut rows = Vec::new();
    for trace in &traces {
        let summaries = storage
            .list_action_summaries(trace.trace_id)
            .map_err(|error| format!("list actions failed: {}: {}", error.stage, error.message))?;
        let action_views = action_views(&summaries);
        let report = evaluate_trace(&model, &action_views);
        rows.push(Row {
            trace_id: trace.trace_id.get(),
            name: trace.display_name.to_string(),
            report,
        });
    }

    match invocation.output_format {
        OutputFormat::Table => {
            let mut table = Table::new(&[
                "TRACE",
                "NAME",
                "STEPS",
                "FITNESS",
                "UNIQUE",
                "CYCLE",
                "CE",
                "MAX_SURPRISE",
                "SELF_LOOP",
                "ERRORS",
            ]);
            for row in &rows {
                table.push(vec![
                    row.trace_id.to_string(),
                    row.name.clone(),
                    row.report.steps.to_string(),
                    format!("{:.2}", row.report.fitness),
                    row.report.unique_states.to_string(),
                    format!("{:.3}", row.report.final_cycle_rate),
                    format!("{:.3}", row.report.trace_ce_bits),
                    format!("{:.3}", row.report.max_surprise_bits),
                    format!("{:.3}", row.report.self_loop_rate),
                    row.report.error_actions.to_string(),
                ]);
            }
            Ok(table.render())
        }
        OutputFormat::Json => serde_json::to_string_pretty(
            &rows
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "trace_id": row.trace_id,
                        "name": row.name,
                        "steps": row.report.steps,
                        "fitness": row.report.fitness,
                        "unique_states": row.report.unique_states,
                        "cycle_rate": row.report.final_cycle_rate,
                        "trace_ce_bits": row.report.trace_ce_bits,
                        "max_surprise_bits": row.report.max_surprise_bits,
                        "self_loop_rate": row.report.self_loop_rate,
                        "error_actions": row.report.error_actions,
                    })
                })
                .collect::<Vec<_>>(),
        )
        .map_err(|error| error.to_string()),
    }
}

fn load_model(invocation: &FsmInvocation) -> Result<fsm_monitor::FsmModel, String> {
    fsm_store(invocation)?
        .load_active_model()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| {
            format!(
                "no active FSM model in {}; run `actrailviewer fsm train` first",
                invocation.fsm_db.display()
            )
        })
}

fn fsm_store(invocation: &FsmInvocation) -> Result<FsmSqliteStore, String> {
    FsmSqliteStore::open(&invocation.fsm_db).map_err(|error| error.to_string())
}

fn open_trace_storage(invocation: &FsmInvocation) -> Result<Box<dyn StorageBackend>, String> {
    let config = if let Some(path) = &invocation.storage_path {
        StorageConfig::sqlite_path(path)
    } else if let Some(path) = &invocation.storage_config_path {
        OperatorConfig::load(path).map(|config| config.storage)?
    } else {
        OperatorConfig::load(&invocation.config_path).map(|config| config.storage)?
    };
    if let Some(path) = config.path()
        && !path.exists()
    {
        return Err(format!("storage path does not exist: {}", path.display()));
    }
    open_storage_backend(&config, StorageOpenMode::ReadOnly)
        .map_err(|error| format!("open storage {}: {}", error.stage, error.message))
}

fn trace_filter(names: &[String], ids: &[u64]) -> TraceFilter {
    let mut filter = TraceFilter::default();
    for name in names {
        filter.names.insert(TraceName::new(name));
    }
    for id in ids {
        filter.trace_ids.insert(TraceId::new(*id));
    }
    filter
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

fn compute_stats_json(
    model: &FsmModel,
    traces: &[TraceRecord],
    storage: &dyn StorageBackend,
) -> Result<String, String> {
    let mut reports: Vec<(&TraceRecord, TraceReport)> = Vec::with_capacity(traces.len());
    for trace in traces {
        let summaries = storage
            .list_action_summaries(trace.trace_id)
            .map_err(|error| format!("list actions failed: {}: {}", error.stage, error.message))?;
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
    }))
    .map_err(|error| error.to_string())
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

fn render_train_table(
    model: &fsm_monitor::FsmModel,
    model_id: u64,
    invocation: &FsmInvocation,
) -> String {
    let mut table = Table::new(&[
        "MODEL",
        "TRACES",
        "STEPS",
        "ALPHABET",
        "STATES",
        "TRANSITIONS",
        "DROPPED",
        "GRANULARITY",
    ]);
    table.push(vec![
        model_id.to_string(),
        model.trace_count.to_string(),
        model.symbol_counts.iter().sum::<u64>().to_string(),
        model.alphabet.len().to_string(),
        model.state_count().to_string(),
        model
            .transitions
            .iter()
            .map(Vec::len)
            .sum::<usize>()
            .to_string(),
        model.rare_dropped.len().to_string(),
        model.options.granularity.as_str().to_string(),
    ]);
    let mut output = table.render();
    output.push_str(&format!(
        "\nmodel written to {}",
        invocation.fsm_db.display()
    ));
    output
}

fn finding_row(model: &fsm_monitor::FsmModel, finding: &FsmFinding) -> Vec<String> {
    match finding {
        FsmFinding::LoopDetected {
            step,
            cycle_rate,
            unique_states,
            symbol,
            ..
        } => vec![
            step.to_string(),
            "loop".to_string(),
            model.symbol_name(*symbol).unwrap_or("?").to_string(),
            "-".to_string(),
            format!("{cycle_rate:.3}"),
            unique_states.to_string(),
            "-".to_string(),
        ],
        FsmFinding::LoopRecovered {
            ended_step,
            cycle_rate,
            ..
        } => vec![
            ended_step.to_string(),
            "recovered".to_string(),
            "-".to_string(),
            "-".to_string(),
            format!("{cycle_rate:.3}"),
            "-".to_string(),
            "-".to_string(),
        ],
        FsmFinding::HighSurprise {
            step,
            symbol,
            state,
            bits,
        } => vec![
            step.to_string(),
            "surprise".to_string(),
            model.symbol_name(*symbol).unwrap_or("?").to_string(),
            model.state_name(*state).to_string(),
            "-".to_string(),
            "-".to_string(),
            format!("{bits:.3}"),
        ],
    }
}

fn finding_json(model: &fsm_monitor::FsmModel, finding: &FsmFinding) -> serde_json::Value {
    match finding {
        FsmFinding::LoopDetected {
            step,
            cycle_rate,
            unique_states,
            symbol,
            recent,
        } => serde_json::json!({
            "kind": "loop_detected",
            "step": step,
            "symbol": model.symbol_name(*symbol),
            "cycle_rate": cycle_rate,
            "unique_states": unique_states,
            "recent": recent
                .iter()
                .map(|symbol| model.symbol_name(*symbol).unwrap_or("?"))
                .collect::<Vec<_>>(),
        }),
        FsmFinding::LoopRecovered {
            started_step,
            ended_step,
            cycle_rate,
        } => serde_json::json!({
            "kind": "loop_recovered",
            "started_step": started_step,
            "ended_step": ended_step,
            "cycle_rate": cycle_rate,
        }),
        FsmFinding::HighSurprise {
            step,
            symbol,
            state,
            bits,
        } => serde_json::json!({
            "kind": "high_surprise",
            "step": step,
            "symbol": model.symbol_name(*symbol),
            "state": model.state_name(*state),
            "bits": bits,
        }),
    }
}
