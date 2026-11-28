//! A complete target observation with registered process-tree identities.

use crate::{
    ObservedProcessTree, ProcessSelector, ProcessTargetError, ProcessTreeObservationError,
};
use model_core::container::ContainerIdentity;
use process_identity_contracts::ProcessObservation;
use std::os::fd::BorrowedFd;

/// Facts from one target observation; the tree is a scan, not an atomic snapshot.
pub struct ObservedProcessTarget {
    pub root: ProcessObservation,
    pub container: Option<ContainerIdentity>,
    pub tree: ObservedProcessTree,
}

pub enum ProcessTargetObservationError<S, E> {
    Target(ProcessTargetError),
    Tree(ProcessTreeObservationError<S, E>),
}

/// Resolves a target, reads its environment and registers the observed process tree.
/// Already registered identities remain authoritative if a later stage fails.
pub trait ProcessTargetObserver {
    type Error;
    /// A launch descriptor selects and verifies the root directly before observing
    /// its tree. Without a descriptor, resolves the namespace selector.
    fn observe_target(
        &mut self,
        selector: &ProcessSelector,
        launch_pidfd: Option<BorrowedFd<'_>>,
    ) -> Result<ObservedProcessTarget, Self::Error>;
}
