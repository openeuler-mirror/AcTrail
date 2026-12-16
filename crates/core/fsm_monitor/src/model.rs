//! Compact deterministic finite-state machine extracted from agent traces.
//!
//! Because the last-activity merge makes the target of a transition equal to
//! its symbol, the automaton is fully described by unigram counts and
//! directly-follows pair counts. The prefix tree is only needed to visualise
//! step 1; it is not built here.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::error::FsmError;
use crate::options::ModelOptions;

pub type SymbolId = u32;

/// The initial state. Real symbols start at 1.
pub const INIT: SymbolId = 0;

pub const MODEL_SCHEMA_VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorRule {
    pub cycle_threshold: f64,
    pub min_unique_states: u16,
    pub warmup_steps: u32,
    pub surprise_threshold_bits: f64,
}

impl Default for MonitorRule {
    fn default() -> Self {
        Self {
            cycle_threshold: 0.85,
            min_unique_states: 3,
            warmup_steps: 10,
            surprise_threshold_bits: 6.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub symbol: SymbolId,
    pub count: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DroppedTransition {
    pub source: SymbolId,
    pub symbol: SymbolId,
    pub count: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FsmModel {
    pub schema_version: u16,
    pub created_at_unix_nanos: u64,
    pub options: ModelOptions,
    pub trace_count: u64,
    pub alphabet: Vec<String>,
    /// Occurrences of each symbol; index `i` corresponds to symbol `i + 1`.
    pub symbol_counts: Vec<u64>,
    /// Outgoing transitions per state; index 0 is `init`.
    pub transitions: Vec<Vec<Transition>>,
    /// Transitions removed by the rare-transition filter (kept for reports).
    pub rare_dropped: Vec<DroppedTransition>,
    pub monitor: MonitorRule,
    #[serde(skip)]
    index: HashMap<String, SymbolId>,
}

impl FsmModel {
    #[allow(clippy::too_many_arguments)]
    pub fn from_parts(
        options: ModelOptions,
        trace_count: u64,
        alphabet: Vec<String>,
        symbol_counts: Vec<u64>,
        transitions: Vec<Vec<Transition>>,
        rare_dropped: Vec<DroppedTransition>,
        monitor: MonitorRule,
        created_at_unix_nanos: u64,
    ) -> Self {
        let mut model = Self {
            schema_version: MODEL_SCHEMA_VERSION,
            created_at_unix_nanos,
            options,
            trace_count,
            alphabet,
            symbol_counts,
            transitions,
            rare_dropped,
            monitor,
            index: HashMap::new(),
        };
        model.rebuild_index();
        model
    }

    pub fn empty(options: ModelOptions) -> Self {
        Self::from_parts(
            options,
            0,
            Vec::new(),
            Vec::new(),
            vec![Vec::new()],
            Vec::new(),
            MonitorRule::default(),
            0,
        )
    }

    fn rebuild_index(&mut self) {
        self.index = self
            .alphabet
            .iter()
            .enumerate()
            .map(|(index, symbol)| (symbol.clone(), (index + 1) as SymbolId))
            .collect();
    }

    pub fn alphabet_len(&self) -> usize {
        self.alphabet.len()
    }

    pub fn state_count(&self) -> usize {
        self.alphabet.len() + 1
    }

    pub fn symbol_id(&self, name: &str) -> Option<SymbolId> {
        self.index.get(name).copied()
    }

    pub fn symbol_name(&self, symbol: SymbolId) -> Option<&str> {
        symbol
            .checked_sub(1)
            .and_then(|index| self.alphabet.get(index as usize))
            .map(String::as_str)
    }

    pub fn state_name(&self, state: SymbolId) -> &str {
        if state == INIT {
            "init"
        } else {
            self.symbol_name(state).unwrap_or("?")
        }
    }

    pub fn outgoing(&self, state: SymbolId) -> &[Transition] {
        self.transitions
            .get(state as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn outgoing_total(&self, state: SymbolId) -> u64 {
        self.outgoing(state)
            .iter()
            .map(|transition| transition.count)
            .sum()
    }

    pub fn transition_count(&self, state: SymbolId, symbol: SymbolId) -> u64 {
        self.outgoing(state)
            .iter()
            .find(|transition| transition.symbol == symbol)
            .map(|transition| transition.count)
            .unwrap_or(0)
    }

    /// Whether the transition exists in the (rare-filtered) automaton.
    pub fn step(&self, state: SymbolId, symbol: SymbolId) -> Option<SymbolId> {
        self.outgoing(state)
            .iter()
            .any(|transition| transition.symbol == symbol)
            .then_some(symbol)
    }

    /// Additive-smoothed `P(symbol | state)`.
    pub fn probability(&self, state: SymbolId, symbol: SymbolId, alpha: f64) -> f64 {
        let alphabet_len = self.alphabet_len();
        if alphabet_len == 0 {
            return 0.0;
        }
        let total = self.outgoing_total(state);
        let denominator = total as f64 + alpha * alphabet_len as f64;
        if denominator <= 0.0 {
            return 0.0;
        }
        let count = self.transition_count(state, symbol);
        (count as f64 + alpha) / denominator
    }

    pub fn next_distribution(&self, state: SymbolId, alpha: f64) -> Vec<(SymbolId, f64)> {
        let mut distribution: Vec<(SymbolId, f64)> = (1..=self.alphabet_len() as SymbolId)
            .map(|symbol| (symbol, self.probability(state, symbol, alpha)))
            .collect();
        distribution.sort_by(|left, right| {
            right
                .1
                .partial_cmp(&left.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.0.cmp(&right.0))
        });
        distribution
    }

    pub fn to_json(&self) -> Result<String, FsmError> {
        serde_json::to_string(self)
            .map_err(|error| FsmError::new("fsm_model_encode", error.to_string()))
    }

    pub fn from_json(raw: &str) -> Result<Self, FsmError> {
        let mut model: Self = serde_json::from_str(raw)
            .map_err(|error| FsmError::new("fsm_model_decode", error.to_string()))?;
        if model.schema_version != MODEL_SCHEMA_VERSION {
            return Err(FsmError::new(
                "fsm_model_schema",
                format!(
                    "unsupported model schema version {} (expected {})",
                    model.schema_version, MODEL_SCHEMA_VERSION
                ),
            ));
        }
        if model.transitions.len() != model.alphabet.len() + 1 {
            return Err(FsmError::new(
                "fsm_model_shape",
                "transition table does not match the alphabet size",
            ));
        }
        model.rebuild_index();
        Ok(model)
    }
}
