// Tests for the corresponding production module.
use super::*;
use crate::extract::ActionView;
use crate::model::INIT;
use semantic_action::{SemanticActionKind, SemanticActionStatus};

fn action<'a>(kind: SemanticActionKind, title: &'a str) -> ActionView<'a> {
    ActionView {
        action_id: "a",
        kind,
        title,
        status: SemanticActionStatus::Success,
        start_time: SystemTime::UNIX_EPOCH,
    }
}

fn model_of(sequences: &[&[(&str, SemanticActionKind)]]) -> FsmModel {
    let mut trainer = FsmTrainer::new(ModelOptions::default());
    for sequence in sequences {
        let actions: Vec<ActionView<'_>> = sequence
            .iter()
            .map(|(title, kind)| action(*kind, title))
            .collect();
        trainer.observe_trace(&actions);
    }
    trainer.finish()
}

#[test]
fn target_equals_symbol_and_state_count() {
    let model = model_of(&[
        &[
            ("LLM tool call read", SemanticActionKind::LlmToolCall),
            ("LLM tool call bash", SemanticActionKind::LlmToolCall),
        ],
        &[
            ("LLM tool call read", SemanticActionKind::LlmToolCall),
            ("LLM tool call bash", SemanticActionKind::LlmToolCall),
        ],
    ]);
    assert_eq!(model.state_count(), model.alphabet_len() + 1);
    assert_eq!(model.trace_count, 2);
    let read = model.symbol_id("tool:read").unwrap();
    let bash = model.symbol_id("tool:bash").unwrap();
    assert_eq!(model.step(INIT, read), Some(read));
    assert_eq!(model.step(read, bash), Some(bash));
    assert_eq!(model.step(INIT, bash), None);
}

#[test]
fn rare_transition_is_dropped_unless_only_continuation() {
    let model = model_of(&[
        &[
            ("LLM tool call read", SemanticActionKind::LlmToolCall),
            ("LLM tool call bash", SemanticActionKind::LlmToolCall),
        ],
        &[
            ("LLM tool call read", SemanticActionKind::LlmToolCall),
            ("LLM tool call edit", SemanticActionKind::LlmToolCall),
        ],
    ]);
    let read = model.symbol_id("tool:read").unwrap();
    let bash = model.symbol_id("tool:bash").unwrap();
    let edit = model.symbol_id("tool:edit").unwrap();
    assert_eq!(model.step(read, bash), None);
    assert_eq!(model.step(read, edit), None);
    assert_eq!(model.rare_dropped.len(), 2);
    let init_read = model.transition_count(INIT, read);
    assert_eq!(init_read, 2);
}

#[test]
fn rare_filter_keeps_only_continuation() {
    let model = model_of(&[&[
        ("LLM tool call read", SemanticActionKind::LlmToolCall),
        ("LLM tool call bash", SemanticActionKind::LlmToolCall),
    ]]);
    let read = model.symbol_id("tool:read").unwrap();
    let bash = model.symbol_id("tool:bash").unwrap();
    assert_eq!(model.step(read, bash), Some(bash));
    assert!(model.rare_dropped.is_empty());
}
