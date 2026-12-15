// Tests for the corresponding production module.
use super::*;
use crate::model::{FsmModel, MonitorRule, Transition};
use crate::options::ModelOptions;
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
fn counts_steps_above_the_surprise_threshold() {
    let model = FsmModel::from_parts(
        ModelOptions::default(),
        1,
        vec!["tool:a".to_string()],
        vec![1],
        vec![
            Vec::new(),
            vec![Transition {
                symbol: 1,
                count: 1,
            }],
        ],
        Vec::new(),
        MonitorRule::default(),
        0,
    );
    let report = evaluate_trace(
        &model,
        &[action("LLM tool call a"), action("LLM tool call unseen")],
    );
    assert_eq!(report.steps, 2);
    assert_eq!(report.high_surprise_steps, 1);
    assert!(report.max_surprise_bits >= 60.0);
}
