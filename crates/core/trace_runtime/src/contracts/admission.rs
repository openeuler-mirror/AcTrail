//! Completion of an admitted trace and its atomic persistence boundary.

use std::time::SystemTime;

use model_core::diagnostics::DiagnosticKind;
use model_core::ids::TraceId;
use model_core::process::{ProcessMembership, ProcessRecord};
use model_core::trace::{TlsEventToken, TraceRecord};

use crate::commands::TrackTraceRequest;
use crate::registry::RegistryError;
use crate::sensor_plan::SensorPlan;
use process_tree_snapshot_contract::registered::ObservedProcess;

/// Creates a Starting trace from registered process observations.
pub struct BeginTraceAdmission {
    /// Trace metadata and root identity. Root membership starts at `created_at`.
    pub metadata: TrackTraceRequest,
    pub sensor_plan: SensorPlan,
    /// Observed descendants in source order, excluding the root identity.
    /// An absent parent prevents membership creation. Parents need not precede children;
    /// repeated identities use the last observation that has a parent identity.
    pub descendants: Vec<ObservedProcess>,
    /// Observation time for initial descendant memberships.
    pub observed_at: SystemTime,
}

/// Completes a Starting trace after its collection and resource preparation succeeds.
pub struct TraceAdmission {
    pub trace_id: TraceId,
    /// Complete process facts required by this admission, including unchanged identities.
    /// A previous registration or failed admission does not prove durable storage.
    pub processes: Vec<ProcessRecord>,
    /// A stopped launch has no bootstrap gap unless its observation was partial.
    pub launch_mode: bool,
    pub bootstrap_kind: DiagnosticKind,
    pub started_at: SystemTime,
}

/// The records that must be committed together with prepared resource bindings.
pub struct TraceAdmissionRecords {
    pub trace: TraceRecord,
    pub memberships: Vec<ProcessMembership>,
    pub processes: Vec<ProcessRecord>,
}

/// Persists one admission using the storage connection and resource records supplied
/// when the repository is constructed. An error must not leave a partial transaction.
pub trait TraceAdmissionRepository {
    type Error;

    fn persist(&mut self, records: TraceAdmissionRecords) -> Result<(), Self::Error>;
}

/// Durable admission result. The caller may now activate prepared resources.
pub struct AdmittedTrace {
    pub trace: TraceRecord,
    pub tls_event_token: TlsEventToken,
    /// Emit this diagnostic after resource activation. Diagnostic delivery is best effort.
    pub bootstrap_diagnostic: Option<DiagnosticKind>,
}

#[derive(Debug)]
pub enum TraceAdmissionError<E> {
    Activate(RegistryError),
    MissingTrace,
    Persistence(E),
}
