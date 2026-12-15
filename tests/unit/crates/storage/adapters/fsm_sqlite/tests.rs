// Tests for the corresponding production module.
use super::*;
use fsm_monitor::{ActionView, FsmTrainer, ModelOptions};
use semantic_action::{SemanticActionKind, SemanticActionStatus};
use std::time::SystemTime;

fn action<'a>(title: &'a str) -> ActionView<'a> {
    ActionView {
        action_id: "a",
        kind: SemanticActionKind::LlmToolCall,
        title,
        status: SemanticActionStatus::Success,
        start_time: SystemTime::UNIX_EPOCH,
    }
}

#[test]
fn round_trip() {
    let mut trainer = FsmTrainer::new(ModelOptions::default());
    trainer.observe_trace(&[action("LLM tool call read"), action("LLM tool call bash")]);
    trainer.observe_trace(&[action("LLM tool call read"), action("LLM tool call read")]);
    let model = trainer.finish();
    let mut store = FsmSqliteStore::open_in_memory().unwrap();
    let id = store.save_model(&model, &[(1, 2), (2, 2)]).unwrap();
    assert_eq!(store.active_model_id().unwrap(), Some(id));
    let loaded = store.load_active_model().unwrap().unwrap();
    assert_eq!(loaded.alphabet, model.alphabet);
    assert_eq!(loaded.symbol_counts, model.symbol_counts);
    assert_eq!(loaded.transitions, model.transitions);
    assert_eq!(loaded.trace_count, model.trace_count);
    assert_eq!(
        loaded.created_at_unix_nanos > 0,
        model.created_at_unix_nanos > 0
    );
}

#[test]
fn status_and_signature_round_trip() {
    let mut trainer = FsmTrainer::new(ModelOptions::default());
    trainer.observe_trace(&[action("LLM tool call read")]);
    let model = trainer.finish();
    let mut store = FsmSqliteStore::open_in_memory().unwrap();
    let status = FsmBuildStatus {
        state: FsmBuildState::Ready,
        reused: false,
        checked_at_ns: Some(10),
        started_at_ns: Some(1),
        finished_at_ns: Some(2),
        traces_done: 1,
        traces_total: 1,
        model_id: Some(1),
        error: None,
        updated_at_ns: 2,
    };
    let model_id = store
        .save_build_result(
            &model,
            &[(1, 1)],
            Some("{\"corpus_fitness\":1.0}"),
            Some("{\"storage_id\":\"db\"}"),
            Some(&status),
        )
        .unwrap();
    assert_eq!(
        store.load_active_signature_json().unwrap().as_deref(),
        Some("{\"storage_id\":\"db\"}")
    );
    let read = store.read_status().unwrap().unwrap();
    assert_eq!(read.state, FsmBuildState::Ready);
    assert_eq!(read.model_id, Some(model_id));
    assert_eq!(read.started_at_ns, Some(1));
}

#[test]
fn read_only_open_does_not_create_files() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fsm.sqlite");
    {
        let mut store = FsmSqliteStore::open(&path).unwrap();
        let mut trainer = FsmTrainer::new(ModelOptions::default());
        trainer.observe_trace(&[action("LLM tool call read")]);
        let model = trainer.finish();
        store.save_model(&model, &[(1, 1)]).unwrap();
    }
    let store = FsmSqliteStore::open_read_only(&path).unwrap().unwrap();
    assert!(store.load_active_model().unwrap().is_some());
    let missing = directory.path().join("missing.sqlite");
    assert!(FsmSqliteStore::open_read_only(&missing).unwrap().is_none());
    assert!(!missing.exists());
}
