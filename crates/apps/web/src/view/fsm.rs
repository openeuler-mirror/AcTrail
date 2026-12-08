//! FSM model overview for the Stats → Agent Overview card.

use std::collections::HashSet;

use fsm_monitor::{FsmModel, SourceSignature, TOOL_CALL_UNIT};
use fsm_sqlite::{FsmBuildState, FsmSqliteStore};
use serde_json::{Value, json};

use crate::args::FsmWebConfig;

const MAX_GRAPH_NODES: usize = 200;
const MAX_GRAPH_EDGES: usize = 500;

pub(crate) fn fsm_overview_json(fsm: &FsmWebConfig) -> Result<Value, String> {
    if !fsm.enabled {
        return Ok(json!({ "enabled": false }));
    }
    let rebuild = json!({
        "available": fsm
            .control_socket
            .as_ref()
            .is_some_and(|path| path.exists()),
    });
    let Some(store) =
        FsmSqliteStore::open_read_only(&fsm.db_path).map_err(|error| error.to_string())?
    else {
        return Ok(json!({ "enabled": true, "state": "missing", "rebuild": rebuild }));
    };
    let Some(status) = store.read_status().map_err(|error| error.to_string())? else {
        return Ok(json!({ "enabled": true, "state": "missing", "rebuild": rebuild }));
    };
    let rebuild_state = match status.state {
        FsmBuildState::Building => Some("building"),
        _ => None,
    };

    match status.state {
        FsmBuildState::Building => Ok(json!({
            "enabled": true,
            "state": "building",
            "progress": {
                "traces_done": status.traces_done,
                "traces_total": status.traces_total,
                "started_at_ns": status.started_at_ns,
            },
            "rebuild": { "available": rebuild["available"], "state": rebuild_state },
        })),
        FsmBuildState::Error => Ok(json!({
            "enabled": true,
            "state": "error",
            "error": status.error,
            "started_at_ns": status.started_at_ns,
            "finished_at_ns": status.finished_at_ns,
            "rebuild": { "available": rebuild["available"], "state": rebuild_state },
        })),
        FsmBuildState::Ready => {
            let Some(model) = store
                .load_active_model()
                .map_err(|error| error.to_string())?
            else {
                return Ok(json!({ "enabled": true, "state": "missing", "rebuild": rebuild }));
            };
            let metrics = store
                .load_active_stats_json()
                .ok()
                .flatten()
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                .unwrap_or(Value::Null);
            let source = store
                .load_active_signature_json()
                .ok()
                .flatten()
                .and_then(|raw| SourceSignature::from_json(&raw).ok())
                .map(|signature| {
                    json!({
                        "trace_count": signature.trace_count,
                        "storage_id": signature.storage_id,
                        "extractor_version": signature.extractor_version,
                    })
                });
            Ok(json!({
                "enabled": true,
                "state": "ready",
                "reused": status.reused,
                "checked_at_ns": status.checked_at_ns,
                "source": source,
                "model": model_summary(&model, status.model_id),
                "graph": graph_json(&model),
                "metrics": metrics,
                "rebuild": { "available": rebuild["available"], "state": rebuild_state },
            }))
        }
    }
}

fn model_summary(model: &FsmModel, model_id: Option<u64>) -> Value {
    json!({
        "model_id": model_id,
        "created_at_ns": model.created_at_unix_nanos,
        "granularity": model.options.granularity.as_str(),
        "unit": TOOL_CALL_UNIT,
        "alphabet_size": model.alphabet_len(),
        "state_count": model.state_count(),
        "transition_count": model.transitions.iter().map(Vec::len).sum::<usize>(),
        "rare_dropped": model.rare_dropped.len(),
        "trace_count": model.trace_count,
        "steps": model.symbol_counts.iter().sum::<u64>(),
    })
}

fn graph_json(model: &FsmModel) -> Value {
    let mut node_rows: Vec<(u64, String, Value)> = Vec::new();
    node_rows.push((
        model.trace_count,
        "init".to_string(),
        json!({
            "id": "init",
            "label": "init",
            "is_init": true,
            "visits": model.trace_count,
            "out_degree": model.outgoing(0).len(),
            "self_loops": 0,
        }),
    ));
    for (index, name) in model.alphabet.iter().enumerate() {
        let id = index as u32 + 1;
        let visits = model.symbol_counts.get(index).copied().unwrap_or(0);
        let outgoing = model.outgoing(id);
        let self_loops = outgoing
            .iter()
            .filter(|transition| transition.symbol == id)
            .count();
        node_rows.push((
            visits,
            name.clone(),
            json!({
                "id": name,
                "label": name,
                "is_init": false,
                "visits": visits,
                "out_degree": outgoing.len(),
                "self_loops": self_loops,
            }),
        ));
    }

    // Alphabet symbols whose only transitions were removed by the rare filter
    // carry no behavioural information; hide them instead of drawing isolated nodes.
    let mut connected: HashSet<String> = HashSet::new();
    for (source, transitions) in model.transitions.iter().enumerate() {
        if transitions.is_empty() {
            continue;
        }
        connected.insert(model.state_name(source as u32).to_string());
        for transition in transitions {
            if let Some(target) = model.symbol_name(transition.symbol) {
                connected.insert(target.to_string());
            }
        }
    }
    node_rows.retain(|(_, name, _)| connected.contains(name));

    node_rows.sort_by_key(|row| std::cmp::Reverse(row.0));
    let truncated_nodes = node_rows.len() > MAX_GRAPH_NODES;
    node_rows.truncate(MAX_GRAPH_NODES);
    let kept: HashSet<String> = node_rows.iter().map(|(_, name, _)| name.clone()).collect();
    let nodes: Vec<Value> = node_rows.into_iter().map(|(_, _, node)| node).collect();

    let mut edges: Vec<Value> = Vec::new();
    for source in 0..model.transitions.len() {
        let source_name = model.state_name(source as u32);
        if !kept.contains(source_name) {
            continue;
        }
        let total = model.outgoing_total(source as u32);
        for transition in &model.transitions[source] {
            let target = model.symbol_name(transition.symbol).unwrap_or("?");
            if !kept.contains(target) {
                continue;
            }
            edges.push(json!({
                "source": source_name,
                "target": target,
                "symbol": target,
                "count": transition.count,
                "probability": if total == 0 { 0.0 } else { transition.count as f64 / total as f64 },
            }));
        }
    }
    edges.sort_by(|left, right| {
        let left = left["count"].as_u64().unwrap_or(0);
        let right = right["count"].as_u64().unwrap_or(0);
        right.cmp(&left)
    });
    let truncated_edges = edges.len() > MAX_GRAPH_EDGES;
    edges.truncate(MAX_GRAPH_EDGES);

    json!({
        "nodes": nodes,
        "edges": edges,
        "truncated": truncated_nodes || truncated_edges,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fsm_monitor::{ActionView, FsmModel, FsmTrainer, ModelOptions, MonitorRule, Transition};
    use semantic_action::{SemanticActionKind, SemanticActionStatus};

    fn action<'a>(title: &'a str) -> ActionView<'a> {
        ActionView {
            action_id: "a",
            kind: SemanticActionKind::LlmToolCall,
            title,
            status: SemanticActionStatus::Success,
            start_time: std::time::SystemTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn disabled_overview_is_hidden() {
        let fsm = FsmWebConfig {
            enabled: false,
            db_path: "/nonexistent".into(),
            control_socket: None,
        };
        let value = fsm_overview_json(&fsm).unwrap();
        assert_eq!(value["enabled"], false);
    }

    #[test]
    fn missing_database_reports_missing() {
        let fsm = FsmWebConfig {
            enabled: true,
            db_path: "/nonexistent/fsm.sqlite".into(),
            control_socket: None,
        };
        let value = fsm_overview_json(&fsm).unwrap();
        assert_eq!(value["state"], "missing");
        assert_eq!(value["rebuild"]["available"], false);
    }

    #[test]
    fn ready_overview_contains_graph_and_metrics() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("fsm.sqlite");
        let mut trainer = FsmTrainer::new(ModelOptions::default());
        trainer.observe_trace(&[action("LLM tool call read"), action("LLM tool call bash")]);
        let model = trainer.finish();
        let mut store = FsmSqliteStore::open(&path).unwrap();
        let status = fsm_sqlite::FsmBuildStatus {
            state: fsm_sqlite::FsmBuildState::Ready,
            reused: false,
            checked_at_ns: Some(1),
            started_at_ns: Some(1),
            finished_at_ns: Some(2),
            traces_done: 1,
            traces_total: 1,
            model_id: None,
            error: None,
            updated_at_ns: 2,
        };
        store
            .save_build_result(
                &model,
                &[(1, 2)],
                Some("{\"corpus_fitness\":1.0}"),
                None,
                Some(&status),
            )
            .unwrap();
        let fsm = FsmWebConfig {
            enabled: true,
            db_path: path,
            control_socket: None,
        };
        let value = fsm_overview_json(&fsm).unwrap();
        assert_eq!(value["state"], "ready");
        assert_eq!(value["metrics"]["corpus_fitness"], 1.0);
        assert!(value["graph"]["nodes"].as_array().unwrap().len() >= 2);
        assert!(!value["graph"]["edges"].as_array().unwrap().is_empty());
        assert_eq!(value["rebuild"]["available"], false);
    }

    #[test]
    fn graph_hides_states_without_transitions() {
        let model = FsmModel::from_parts(
            ModelOptions::default(),
            2,
            vec!["tool:a".to_string(), "tool:rare".to_string()],
            vec![2, 1],
            vec![
                vec![Transition {
                    symbol: 1,
                    count: 2,
                }],
                vec![Transition {
                    symbol: 1,
                    count: 2,
                }],
                Vec::new(),
            ],
            Vec::new(),
            MonitorRule::default(),
            0,
        );
        let graph = graph_json(&model);
        let ids: Vec<&str> = graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node["id"].as_str().unwrap())
            .collect();
        assert!(ids.contains(&"init"));
        assert!(ids.contains(&"tool:a"));
        assert!(!ids.contains(&"tool:rare"));
        assert_eq!(graph["edges"].as_array().unwrap().len(), 2);
    }
}
