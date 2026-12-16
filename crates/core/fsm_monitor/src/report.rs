//! Offline per-trace signals used to choose scenarios and thresholds.

use std::collections::HashSet;

use crate::extract::{ActionView, ActivityExtractor};
use crate::model::{FsmModel, INIT, SymbolId};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceReport {
    pub steps: usize,
    /// Share of symbols consumed before the first undefined transition.
    pub fitness: f64,
    pub unique_states: usize,
    pub final_cycle_rate: f64,
    pub trace_ce_bits: f64,
    pub max_surprise_bits: f64,
    /// Steps whose surprise is at or above the model's monitor threshold.
    pub high_surprise_steps: usize,
    pub self_loop_rate: f64,
    pub error_actions: usize,
}

impl TraceReport {
    pub fn empty() -> Self {
        Self {
            steps: 0,
            fitness: 1.0,
            unique_states: 0,
            final_cycle_rate: 0.0,
            trace_ce_bits: 0.0,
            max_surprise_bits: 0.0,
            high_surprise_steps: 0,
            self_loop_rate: 0.0,
            error_actions: 0,
        }
    }
}

pub fn evaluate_trace(model: &FsmModel, actions: &[ActionView<'_>]) -> TraceReport {
    let extractor = ActivityExtractor::new(model.options.clone());
    let sequence = extractor.sequence(actions);
    if sequence.is_empty() {
        return TraceReport {
            error_actions: actions
                .iter()
                .filter(|action| action.status == semantic_action::SemanticActionStatus::Error)
                .count(),
            ..TraceReport::empty()
        };
    }

    let alpha = model.options.alpha;
    let mut state: SymbolId = INIT;
    let mut replaying = true;
    let mut consumed = 0usize;
    let mut seen: HashSet<SymbolId> = HashSet::new();
    let mut ce_bits = 0.0f64;
    let mut max_surprise = 0.0f64;
    let mut high_surprise_steps = 0usize;
    let mut self_loops = 0usize;
    let surprise_threshold = model.monitor.surprise_threshold_bits;

    for pair in sequence.windows(2) {
        if pair[0] == pair[1] {
            self_loops += 1;
        }
    }

    for name in &sequence {
        let symbol = model.symbol_id(name);
        let probability = symbol
            .map(|symbol| model.probability(state, symbol, alpha))
            .unwrap_or(0.0);
        let bits = if probability > 0.0 {
            -probability.log2()
        } else {
            60.0
        };
        ce_bits += bits;
        max_surprise = max_surprise.max(bits);
        if bits >= surprise_threshold {
            high_surprise_steps += 1;
        }

        let next = symbol.and_then(|symbol| model.step(state, symbol));
        if replaying {
            if next.is_some() {
                consumed += 1;
            } else {
                replaying = false;
            }
        }
        state = next.unwrap_or(INIT);
        seen.insert(state);
    }

    let steps = sequence.len();
    TraceReport {
        steps,
        fitness: consumed as f64 / steps as f64,
        unique_states: seen.len(),
        final_cycle_rate: (steps as f64 - seen.len() as f64) / steps as f64,
        trace_ce_bits: ce_bits / steps as f64,
        max_surprise_bits: max_surprise,
        high_surprise_steps,
        self_loop_rate: if steps > 1 {
            self_loops as f64 / (steps - 1) as f64
        } else {
            0.0
        },
        error_actions: actions
            .iter()
            .filter(|action| action.status == semantic_action::SemanticActionStatus::Error)
            .count(),
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/crates/core/fsm_monitor/report/tests.rs"]
mod tests;
