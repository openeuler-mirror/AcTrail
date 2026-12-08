//! Public target selection and launch descriptor verification contracts.

use std::fmt;
use std::os::fd::BorrowedFd;

use process_identity_contracts::{NamespaceIdentity, ProcessObservation};

#[path = "targets/observation.rs"]
mod observation;
pub use observation::{
    ObservedProcessTarget, ProcessTargetObservationError, ProcessTargetObserver,
};

/// Locates a currently visible process by PID within a specific PID namespace.
/// These coordinates select a process and are not a stable internal process ID.
#[derive(Clone, Debug)]
pub struct ProcessSelector {
    pub namespace_pid: u32,
    pub pid_namespace: NamespaceIdentity,
}

#[derive(Debug)]
pub enum ProcessTargetError {
    Resolution(String),
    LaunchDescriptor(String),
}

impl fmt::Display for ProcessTargetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resolution(message) | Self::LaunchDescriptor(message) => {
                formatter.write_str(message)
            }
        }
    }
}

/// Resolves process targets without allocating identities or changing process state.
pub trait ProcessTargetResolver {
    /// Reads recognized container and pod metadata using the observer-visible host PID.
    /// None means unavailable or unrecognized metadata, not proof of host execution.
    fn read_container_identity(
        &self,
        host_pid: u32,
    ) -> Option<model_core::container::ContainerIdentity>;
    /// Returns the unique visible process matching the namespace coordinates.
    /// Missing, unknown or ambiguous targets return a resolution error.
    fn resolve_target(
        &self,
        selector: &ProcessSelector,
    ) -> Result<ProcessObservation, ProcessTargetError>;

    /// Reads the target through the borrowed pidfd and verifies its namespace
    /// coordinates against the selector, without enumerating other processes.
    /// The descriptor remains owned by the caller. This operation neither resumes
    /// the process nor substitutes for generation checks during kernel binding.
    fn verify_launch_target(
        &self,
        selector: &ProcessSelector,
        pidfd: BorrowedFd<'_>,
    ) -> Result<ProcessObservation, ProcessTargetError>;
}
