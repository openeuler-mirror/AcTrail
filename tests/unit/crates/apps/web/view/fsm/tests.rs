// Tests for the corresponding production module.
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
