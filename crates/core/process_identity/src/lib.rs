//! Process identity observation, coordinate resolution, and logical-ID management.

mod access;
mod contract;
mod manager;
mod registration;
mod service;
mod target;
mod tree;

pub use access::{ProcessIdentityAccess, ProcessIdentityLookup};
pub use contract::{
    IdentityLookupError, ProcessIdentityReader, ProcessLiveness, TaskLookupError, TaskProcess,
};
pub use manager::{
    HostProcessLookup, ProcessIdentityError, ProcessIdentityManager, ProcessResolution,
};
pub use process_identity_contracts::ProcessIdAllocator;
pub use process_tree_snapshot_contract::registered::{ObservedProcess, ObservedProcessTree};
pub use registration::ProcessRegistrationError;
pub use service::ProcessService;
pub use target::{
    ObservedProcessTarget, ProcessSelector, ProcessTargetError, ProcessTargetObservationError,
    ProcessTargetObserver, ProcessTargetResolver,
};
pub use tree::ProcessTreeObservationError;
