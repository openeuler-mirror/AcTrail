//! Lifecycle contracts for live collector instances.

mod preparation;
pub use preparation::{
    PendingPreparation, PreparationProgress, PreparedTlsProbes, TlsPreparation,
    TlsPreparationInput, TlsPreparationRequest,
};

use collector_binding::{PreparedTraceBinding, TraceBindingHandle, TraceBindingRequest};
use collector_capability::CollectorDescriptor;
use collector_event::RawCollectorEvent;
use collector_stats::CollectorStats;
use model_core::ids::TraceId;
use payload_event::RawPayloadSegment;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CollectorError {
    pub stage: String,
    pub message: String,
}

impl CollectorError {
    pub fn new(stage: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            stage: stage.into(),
            message: message.into(),
        }
    }
}

pub trait CollectorInstance {
    fn descriptor(&self) -> &CollectorDescriptor;
    fn bind_trace(
        &mut self,
        request: &TraceBindingRequest,
    ) -> Result<TraceBindingHandle, CollectorError>;
    /// Removes bindings and retains completed tail observations for normal polling.
    /// Admission cleanup uses this when no caller can process a stop result yet.
    fn unbind_trace(&mut self, trace_id: TraceId) -> Result<(), CollectorError>;
    /// Stops this trace and transfers its already-collected, undelivered tail batch.
    /// Other traces' queued events remain available to normal polling. On failure,
    /// completed tails stay queued for polling or a later stop attempt.
    /// Callers drain current transport work first; this is not a kernel-event barrier.
    fn stop_trace(&mut self, trace_id: TraceId) -> Result<CollectorPollBatch, CollectorError>;
    fn poll_batch(&mut self) -> Result<CollectorPollBatch, CollectorError>;
    /// True when userspace queues contain events that need polling even without bindings.
    fn has_pending_events(&self) -> bool;
    /// Drain the kernel transport buffer into userspace without decoding.
    ///
    /// Best-effort: call after expensive processing to shrink the ring-buffer
    /// starvation window. Default is a no-op.
    fn flush_transport(&mut self) -> Result<(), CollectorError> {
        Ok(())
    }
    fn stats(&self) -> CollectorStats;
    /// Lightweight active-binding count used by the drain loop on every cycle.
    /// Defaults to `stats().active_bindings`; collectors that track the count
    /// directly should override it to avoid building a full stats snapshot.
    fn active_binding_trace_count(&self) -> usize {
        self.stats().active_bindings
    }
}

/// Complete prepared binding operations used by admission orchestration.
pub trait PreparedTraceCollector: CollectorInstance {
    /// Binds the target, installs probes and seeds members. Later internal failure
    /// releases the newly created binding; rejection must not remove an existing one.
    /// The caller keeps probe files pinned until this operation returns.
    fn bind_prepared_trace(
        &mut self,
        request: PreparedTraceBinding<'_>,
    ) -> Result<TraceBindingHandle, CollectorError>;
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CollectorPollBatch {
    pub observations: Vec<RawCollectorEvent>,
    pub payload_segments: Vec<RawPayloadSegment>,
    pub payload_stream_closes: Vec<payload_event::RawPayloadStreamClose>,
}
