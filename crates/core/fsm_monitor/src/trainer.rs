//! Streaming trainer for the directly-follows automaton.

use std::collections::{BTreeMap, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::extract::{ActionView, ActivityExtractor};
use crate::model::{DroppedTransition, FsmModel, INIT, MonitorRule, SymbolId, Transition};
use crate::options::ModelOptions;

pub struct FsmTrainer {
    options: ModelOptions,
    extractor: ActivityExtractor,
    symbols: Vec<String>,
    index: HashMap<String, SymbolId>,
    symbol_counts: HashMap<SymbolId, u64>,
    pair_counts: HashMap<(SymbolId, SymbolId), u64>,
    trace_count: u64,
}

impl FsmTrainer {
    pub fn new(options: ModelOptions) -> Self {
        Self {
            extractor: ActivityExtractor::new(options.clone()),
            options,
            symbols: Vec::new(),
            index: HashMap::new(),
            symbol_counts: HashMap::new(),
            pair_counts: HashMap::new(),
            trace_count: 0,
        }
    }

    pub fn options(&self) -> &ModelOptions {
        &self.options
    }

    pub fn trace_count(&self) -> u64 {
        self.trace_count
    }

    /// Add one trace. Actions are already ordered by `(start_time, action_id)`.
    pub fn observe_trace(&mut self, actions: &[ActionView<'_>]) {
        self.trace_count += 1;
        let sequence = self.extractor.sequence(actions);
        let mut previous = INIT;
        for name in sequence {
            let symbol = self.intern(name);
            *self.symbol_counts.entry(symbol).or_insert(0) += 1;
            *self.pair_counts.entry((previous, symbol)).or_insert(0) += 1;
            previous = symbol;
        }
    }

    pub fn finish(self) -> FsmModel {
        let FsmTrainer {
            options,
            extractor: _,
            mut symbols,
            index: _,
            symbol_counts,
            pair_counts,
            trace_count,
        } = self;

        let mut order: Vec<usize> = (0..symbols.len()).collect();
        order.sort_by(|left, right| symbols[*left].cmp(&symbols[*right]));
        let mut remap = vec![INIT; symbols.len() + 1];
        for (new_index, old_index) in order.iter().enumerate() {
            remap[old_index + 1] = (new_index + 1) as SymbolId;
        }
        let alphabet: Vec<String> = order.iter().map(|old| symbols[*old].clone()).collect();

        let mut sorted_counts = vec![0u64; symbols.len()];
        for (old_symbol, count) in symbol_counts {
            let new_symbol = remap[old_symbol as usize];
            if new_symbol != INIT {
                sorted_counts[(new_symbol - 1) as usize] += count;
            }
        }

        let mut remapped_pairs: HashMap<(SymbolId, SymbolId), u64> = HashMap::new();
        for ((source, symbol), count) in pair_counts {
            let new_source = if source == INIT {
                INIT
            } else {
                remap[source as usize]
            };
            let new_symbol = remap[symbol as usize];
            if new_symbol != INIT {
                *remapped_pairs.entry((new_source, new_symbol)).or_insert(0) += count;
            }
        }

        let state_count = alphabet.len() + 1;
        let mut outgoing: Vec<BTreeMap<SymbolId, u64>> = vec![BTreeMap::new(); state_count];
        for ((source, symbol), count) in remapped_pairs {
            outgoing[source as usize].insert(symbol, count);
        }

        let mut transitions = vec![Vec::new(); state_count];
        let mut rare_dropped = Vec::new();
        for (source, bucket) in outgoing.into_iter().enumerate() {
            let out_degree = bucket.len();
            for (symbol, count) in bucket {
                if options.filter_rare && count == 1 && out_degree > 1 {
                    rare_dropped.push(DroppedTransition {
                        source: source as SymbolId,
                        symbol,
                        count,
                    });
                } else {
                    transitions[source].push(Transition { symbol, count });
                }
            }
        }

        symbols.clear();
        FsmModel::from_parts(
            options,
            trace_count,
            alphabet,
            sorted_counts,
            transitions,
            rare_dropped,
            MonitorRule::default(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as u64,
        )
    }

    fn intern(&mut self, name: String) -> SymbolId {
        if let Some(symbol) = self.index.get(&name) {
            return *symbol;
        }
        let symbol = (self.symbols.len() + 1) as SymbolId;
        self.index.insert(name.clone(), symbol);
        self.symbols.push(name);
        symbol
    }
}

#[cfg(test)]
mod tests {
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
}
