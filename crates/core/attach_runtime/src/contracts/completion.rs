//! Component ports and prepared inputs for the synchronous admission commit stage.

use super::StartedAttachment;
use collector_binding::DynamicTlsProbePlan;
use collector_instance::PreparedTraceCollector;
use model_core::trace::TraceRecord;
use resource_profiling::{
    ManagedScopePersistence,
    contracts::{ResourceAdmission, ResourceBindingRecords},
};
use std::os::fd::OwnedFd;
use trace_runtime::contracts::TraceAdmissionRecords;

/// A Starting trace whose process facts and TLS files have already been prepared.
/// The caller keeps TLS files pinned until execution returns. A launch descriptor
/// is required only when a host collector is selected for a stopped launch.
pub(crate) struct PreparedAttachment<'a> {
    pub started: StartedAttachment,
    pub launch_pidfd: Option<OwnedFd>,
    pub tls_plans: &'a [DynamicTlsProbePlan],
}

/// Borrowed component capabilities. No component state is transferred or copied.
pub struct AdmissionComponents<'a, P, C> {
    pub collector: &'a mut dyn PreparedTraceCollector,
    pub resources: &'a mut dyn ResourceAdmission,
    pub processes: &'a mut P,
    pub preparation: &'a mut C,
    pub persistence: &'a mut dyn AdmissionPersistence,
}

/// Concrete storage implements atomic trace admission and later managed-scope writes.
pub trait AdmissionPersistence: ManagedScopePersistence {
    /// Commits processes, trace, memberships and external bindings together.
    /// Failure must leave no partial transaction.
    fn persist_admission(
        &mut self,
        records: TraceAdmissionRecords,
        bindings: ResourceBindingRecords,
    ) -> Result<(), AttachmentError>;
    /// Persists failure after trace commit when resource completion cannot finish.
    fn persist_failed_trace(&mut self, trace: &TraceRecord) -> Result<(), AttachmentError>;
}

/// Primary failure stage and message, with cleanup failures appended to the message.
#[derive(Debug)]
pub struct AttachmentError {
    pub stage: String,
    pub message: String,
}

impl AttachmentError {
    pub fn new(stage: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            stage: stage.into(),
            message: message.into(),
        }
    }
}

impl From<resource_profiling::ProfilingError> for AttachmentError {
    fn from(error: resource_profiling::ProfilingError) -> Self {
        Self::new(error.code, error.message)
    }
}
impl From<collector_instance::CollectorError> for AttachmentError {
    fn from(error: collector_instance::CollectorError) -> Self {
        Self::new(error.stage, error.message)
    }
}
