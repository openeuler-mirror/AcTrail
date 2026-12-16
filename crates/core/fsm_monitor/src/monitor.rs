//! Per-trace runtime monitor: cycle-rate loops and surprising transitions.
//!
//! The monitor is event-driven and keeps O(alphabet) state per active trace.
//! It is not wired into the daemon recording path; callers feed it batches on
//! demand.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use model_core::ids::TraceId;

use crate::extract::{ActionView, ActivityExtractor, MAX_RECENT};
use crate::model::{FsmModel, INIT, SymbolId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FsmMonitorConfig {
    /// Stop emitting high-surprise findings after this many per trace.
    pub max_surprise_findings: usize,
    /// Require the cycle-rate to fall this far below the threshold to recover.
    pub loop_recovery_margin_millis: u16,
}

impl Default for FsmMonitorConfig {
    fn default() -> Self {
        Self {
            max_surprise_findings: 8,
            loop_recovery_margin_millis: 50,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FsmFinding {
    LoopDetected {
        step: u32,
        cycle_rate: f64,
        unique_states: usize,
        symbol: SymbolId,
        recent: Vec<SymbolId>,
    },
    LoopRecovered {
        started_step: u32,
        ended_step: u32,
        cycle_rate: f64,
    },
    HighSurprise {
        step: u32,
        symbol: SymbolId,
        state: SymbolId,
        bits: f64,
    },
}

struct TraceRuntime {
    state: SymbolId,
    steps: u32,
    seen: Vec<u64>,
    seen_count: usize,
    loop_started_step: Option<u32>,
    surprise_findings: usize,
    recent: VecDeque<SymbolId>,
}

impl TraceRuntime {
    fn new(state_count: usize) -> Self {
        Self {
            state: INIT,
            steps: 0,
            seen: vec![0; state_count.div_ceil(64)],
            seen_count: 0,
            loop_started_step: None,
            surprise_findings: 0,
            recent: VecDeque::with_capacity(MAX_RECENT),
        }
    }

    fn mark_seen(&mut self, state: SymbolId) {
        let word = state as usize / 64;
        let bit = 1u64 << (state as usize % 64);
        if let Some(value) = self.seen.get_mut(word)
            && *value & bit == 0
        {
            *value |= bit;
            self.seen_count += 1;
        }
    }

    fn cycle_rate(&self) -> f64 {
        if self.steps == 0 {
            0.0
        } else {
            (self.steps as f64 - self.seen_count as f64) / self.steps as f64
        }
    }

    fn remember(&mut self, symbol: SymbolId) {
        if self.recent.len() == MAX_RECENT {
            self.recent.pop_front();
        }
        self.recent.push_back(symbol);
    }
}

pub struct FsmMonitor {
    model: Arc<FsmModel>,
    extractor: ActivityExtractor,
    config: FsmMonitorConfig,
    traces: HashMap<TraceId, TraceRuntime>,
}

impl FsmMonitor {
    pub fn new(model: Arc<FsmModel>, config: FsmMonitorConfig) -> Self {
        let extractor = ActivityExtractor::new(model.options.clone());
        Self {
            model,
            extractor,
            config,
            traces: HashMap::new(),
        }
    }

    pub fn model(&self) -> &FsmModel {
        &self.model
    }

    pub fn observe(&mut self, trace_id: TraceId, actions: &[ActionView<'_>]) -> Vec<FsmFinding> {
        let state_count = self.model.state_count();
        let sequence = self.extractor.sequence(actions);
        let runtime = self
            .traces
            .entry(trace_id)
            .or_insert_with(|| TraceRuntime::new(state_count));
        let mut findings = Vec::new();
        let rule = self.model.monitor;
        let alpha = self.model.options.alpha;
        for name in sequence {
            let Some(symbol) = self.model.symbol_id(&name) else {
                continue;
            };
            let previous_state = runtime.state;
            let probability = self.model.probability(previous_state, symbol, alpha);
            let bits = if probability > 0.0 {
                -probability.log2()
            } else {
                f64::INFINITY
            };
            if (bits.is_infinite() || bits >= rule.surprise_threshold_bits)
                && runtime.surprise_findings < self.config.max_surprise_findings
            {
                runtime.surprise_findings += 1;
                findings.push(FsmFinding::HighSurprise {
                    step: runtime.steps + 1,
                    symbol,
                    state: previous_state,
                    bits,
                });
            }

            let next_state = self.model.step(previous_state, symbol).unwrap_or(INIT);
            runtime.state = next_state;
            runtime.steps += 1;
            runtime.mark_seen(next_state);
            runtime.remember(symbol);
            let cycle_rate = runtime.cycle_rate();

            if runtime.loop_started_step.is_none()
                && runtime.steps >= rule.warmup_steps
                && cycle_rate > rule.cycle_threshold
                && runtime.seen_count >= rule.min_unique_states as usize
            {
                runtime.loop_started_step = Some(runtime.steps);
                findings.push(FsmFinding::LoopDetected {
                    step: runtime.steps,
                    cycle_rate,
                    unique_states: runtime.seen_count,
                    symbol,
                    recent: runtime.recent.iter().copied().collect(),
                });
            } else if let Some(started_step) = runtime.loop_started_step {
                let margin = self.config.loop_recovery_margin_millis as f64 / 1000.0;
                if cycle_rate + margin < rule.cycle_threshold {
                    runtime.loop_started_step = None;
                    findings.push(FsmFinding::LoopRecovered {
                        started_step,
                        ended_step: runtime.steps,
                        cycle_rate,
                    });
                }
            }
        }
        findings
    }

    pub fn finish_trace(&mut self, trace_id: TraceId) -> Vec<FsmFinding> {
        let Some(runtime) = self.traces.remove(&trace_id) else {
            return Vec::new();
        };
        match runtime.loop_started_step {
            Some(started_step) => vec![FsmFinding::LoopRecovered {
                started_step,
                ended_step: runtime.steps,
                cycle_rate: runtime.cycle_rate(),
            }],
            None => Vec::new(),
        }
    }

    pub fn active_trace_count(&self) -> usize {
        self.traces.len()
    }
}
