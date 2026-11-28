//! Shared process identity values and the allocation port, without runtime state.

mod allocation;
mod model;

pub use allocation::ProcessIdAllocator;

pub use model::{
    HostProcessCoordinates, NamespaceIdentity, NamespaceProcessCoordinates, ProcessIdentity,
    ProcessObservation, ProcessRecord, ProcessResolutionState,
};
