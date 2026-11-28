//! Complete admission requests and owned progress returned to a scheduler.

use super::{AdmissionError, AdmissionMode, AttachmentError, PlannedAttachment};
use collector_instance::{PendingPreparation, TlsPreparationInput};
use config_core::trace_snapshot::CaptureProfileSnapshot;
use model_core::ids::TraceName;
use process_identity::{ProcessSelector, ProcessTargetError};
use std::collections::BTreeSet;
use std::os::fd::{OwnedFd, RawFd};
use trace_runtime::{contracts::AdmittedTrace, registry::RegistryError};

/// Authorized target and selected profile. A stopped launch supplies its owned pidfd;
/// the caller keeps the child stopped until the completed admission is acknowledged.
/// TLS candidates are paths in the target filesystem, in preferred discovery order.
pub struct AttachmentRequest {
    pub target: ProcessSelector,
    pub display_name: TraceName,
    pub tags: BTreeSet<String>,
    pub host_id: Option<String>,
    pub profile: CaptureProfileSnapshot,
    pub mode: AdmissionMode,
    pub launch_pidfd: Option<OwnedFd>,
    pub tls: TlsPreparationInput,
}

/// Owns only this admission's immutable plan, target descriptor and collection work.
/// Waiting operations borrow no long-lived component and create no Trace or binding.
pub struct AttachmentOperation<P> {
    pub(crate) request: PlannedAttachment,
    pub(crate) preparation: P,
}
impl<P: PendingPreparation> AttachmentOperation<P> {
    /// Poll readiness, then pass this operation to advance_attachment. The descriptor
    /// stays valid while this operation is owned; worker failure also signals readiness.
    pub fn poll_fd(&self) -> RawFd {
        self.preparation.poll_fd()
    }
}

pub enum AttachmentProgress<P> {
    Waiting(AttachmentOperation<P>),
    Ready(CompletedAttachment),
}

/// Admission is committed and its selected collection/resource components are active.
/// Diagnostic persistence is a separate fail-local operation of the application.
pub struct CompletedAttachment {
    pub admitted: AdmittedTrace,
    pub launch_mode: bool,
    pub bootstrap_message: &'static str,
}

/// Preserves typed process errors so adapters retain their storage and identity stages.
pub enum AttachmentFailure<E> {
    Target(ProcessTargetError),
    Observation(E),
    Trace(RegistryError),
    Admission(AdmissionError),
    Completion(AttachmentError),
}
impl<E> From<AttachmentError> for AttachmentFailure<E> {
    fn from(error: AttachmentError) -> Self {
        Self::Completion(error)
    }
}
