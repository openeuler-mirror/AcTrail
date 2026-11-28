//! Persistence required for managed scope admission and startup recovery.

use crate::ProfilingError;
use crate::model::resource_scope::TraceResourceScope;
use model_core::ids::TraceId;
use model_core::process::ProcessIdentity;

#[derive(Clone)]
pub struct ManagedRecoveryRecord {
    pub scope: TraceResourceScope,
    pub root: ProcessIdentity,
}

/// Transactions and trace/event mutations belong to the persistence adapter.
pub trait ManagedScopePersistence {
    /// Stores an admitted scope before its runtime sampling state is activated.
    fn persist_scope(&mut self, scope: &TraceResourceScope) -> Result<(), ProfilingError>;
    fn prepare_recovery(&mut self) -> Result<Vec<ManagedRecoveryRecord>, ProfilingError>;
    fn finalize_lost_scope(&mut self, trace: TraceId, reason: &str) -> Result<(), ProfilingError>;
}
