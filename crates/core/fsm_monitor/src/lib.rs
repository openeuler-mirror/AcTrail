//! Finite-state machines from AcTrail agent traces.
//!
//! This crate is the pure-Rust core of the `experimental/agent_fsm` prototype:
//! activity extraction (`phi`), streaming automaton training, next-step
//! probabilities, a per-trace cycle-rate/surprise monitor and offline reports.
//! It performs no I/O, runs no threads and is not part of the recording path.

pub mod error;
pub mod extract;
pub mod model;
pub mod monitor;
pub mod options;
pub mod report;
pub mod signature;
pub mod trainer;

pub use error::FsmError;
pub use extract::{ActionView, ActivityExtractor, category_of_kind, command_category, glob_match};
pub use model::{
    DroppedTransition, FsmModel, INIT, MODEL_SCHEMA_VERSION, MonitorRule, SymbolId, Transition,
};
pub use monitor::{FsmFinding, FsmMonitor, FsmMonitorConfig};
pub use options::{Granularity, ModelOptions, TOOL_CALL_UNIT};
pub use report::{TraceReport, evaluate_trace};
pub use signature::{EXTRACTOR_VERSION, SourceSignature, combine_hash, fnv1a_bytes, fnv1a_u64};
pub use trainer::FsmTrainer;
