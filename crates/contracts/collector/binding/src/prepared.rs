//! Inputs for binding a target with prepared TLS probes and initial process members.

use std::os::fd::OwnedFd;
use std::path::PathBuf;

use model_core::binary_identity::BinaryIdentity;
use model_core::process::ProcessRecord;

use crate::TraceBindingRequest;

/// Detector-produced TLS locations and the identities of the files they describe.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DynamicTlsProbePlan {
    /// Target executable path, kept accessible throughout attachment.
    pub target: PathBuf,
    pub target_identity: BinaryIdentity,
    /// File containing the probe locations, kept accessible throughout attachment.
    pub binary: PathBuf,
    pub binary_identity: BinaryIdentity,
    /// TLS implementation identifier understood by the collector.
    pub provider: String,
    /// Detector-produced provider-specific probe locations.
    pub points: String,
}

/// Existing targets are running; launch targets remain stopped until client admission ends.
pub enum TraceBindingTarget {
    Existing,
    /// Transfers the verified process descriptor into the collector's launch binding.
    Launch(OwnedFd),
}

/// Complete inputs for a new collector binding, with no trace lifecycle ownership.
pub struct PreparedTraceBinding<'a> {
    pub binding: &'a TraceBindingRequest,
    pub target: TraceBindingTarget,
    /// The caller keeps any files backing these paths pinned until binding returns.
    pub tls_plans: &'a [DynamicTlsProbePlan],
    /// Registered records for the trace's initial collection members.
    pub members: Vec<ProcessRecord>,
}
