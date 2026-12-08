//! Preparation capabilities that keep analysis and pinned probe files inside collection.

use std::os::fd::RawFd;
use std::path::PathBuf;

use collector_binding::DynamicTlsProbePlan;

use crate::CollectorError;

/// Candidate paths are interpreted in the target's filesystem. Explicit plans
/// retain their order; discovery may append plans according to collection configuration.
#[derive(Default)]
pub struct TlsPreparationInput {
    pub candidates: Vec<PathBuf>,
    pub plans: Vec<DynamicTlsProbePlan>,
}

pub struct TlsPreparationRequest {
    pub host_pid: u32,
    pub input: TlsPreparationInput,
}

/// The owner keeps this operation alive while polling its completion descriptor.
/// Readiness includes worker failure; advancing reports the result without blocking.
pub trait PendingPreparation {
    fn poll_fd(&self) -> RawFd;
}

/// Probe paths remain accessible until this value is dropped. Keep it alive through
/// binding; callers receive descriptors without gaining access to pinning internals.
pub trait PreparedTlsProbes {
    fn plans(&self) -> &[DynamicTlsProbePlan];
}

pub enum PreparationProgress<P, R> {
    Waiting(P),
    Ready(R),
}

/// Owns TLS discovery, plan merging and temporary file resources. Failed operations
/// release their preparation resources and do not alter live collector bindings.
pub trait TlsPreparation {
    type Pending: PendingPreparation;
    type Prepared: PreparedTlsProbes;

    /// Applies this component's discovery configuration to the supplied inputs.
    fn requires_preparation(&self, input: &TlsPreparationInput) -> bool;
    /// Starts preparation and returns without waiting for binary analysis.
    fn begin_preparation(
        &mut self,
        request: TlsPreparationRequest,
    ) -> Result<PreparationProgress<Self::Pending, Self::Prepared>, CollectorError>;
    /// Polls one outstanding lookup and may submit the next before yielding again.
    fn advance_preparation(
        &mut self,
        pending: Self::Pending,
    ) -> Result<PreparationProgress<Self::Pending, Self::Prepared>, CollectorError>;
}
