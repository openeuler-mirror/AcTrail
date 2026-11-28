//! Public complete admission operations and component construction ports.

mod admission;
mod completion;
mod initialization;
mod operation;

pub use admission::AdmissionError;
pub use admission::AdmissionMode;
pub(crate) use admission::{AdmissionRequest, PreparedAdmission};
pub(crate) use completion::PreparedAttachment;
pub use completion::{AdmissionComponents, AdmissionPersistence, AttachmentError};
pub(crate) use initialization::{PlannedAttachment, StartedAttachment};
pub use operation::{
    AttachmentFailure, AttachmentOperation, AttachmentProgress, AttachmentRequest,
    CompletedAttachment,
};
