//! Own process identity state, observation sources, and the persistent allocation port.

use std::os::fd::BorrowedFd;

use process_identity_contracts::{ProcessIdentity, ProcessObservation, ProcessRecord};
use process_tree_snapshot_contract::snapshot::ProcessTreeSnapshotter;

use crate::{
    HostProcessLookup, IdentityLookupError, ObservedProcessTree, ProcessIdAllocator,
    ProcessIdentityAccess, ProcessIdentityError, ProcessIdentityLookup, ProcessIdentityManager,
    ProcessIdentityReader, ProcessRegistrationError, ProcessResolution, ProcessSelector,
    ProcessTargetError, ProcessTargetResolver, ProcessTreeObservationError,
};

/// Owns one registry. Sources and allocation are connected once at construction.
pub struct ProcessService<R, S, E> {
    identities: ProcessIdentityManager,
    reader: R,
    snapshotter: S,
    allocator: Box<dyn ProcessIdAllocator<Error = E>>,
}

impl<R, S, E> ProcessService<R, S, E> {
    /// Checks liveness through the same process source used by this service.
    pub fn process_is_gone(&self, host: &process_identity_contracts::HostProcessCoordinates) -> bool
    where
        R: crate::ProcessLiveness,
    {
        self.reader.process_is_gone(host)
    }
    /// Restores identity records and reserves the initial range before serving requests.
    pub fn restore(
        reader: R,
        snapshotter: S,
        mut allocator: Box<dyn ProcessIdAllocator<Error = E>>,
        records: impl IntoIterator<Item = ProcessRecord>,
    ) -> Result<Self, ProcessRegistrationError<E>> {
        let block = allocator
            .reserve_block()
            .map_err(ProcessRegistrationError::Allocation)?;
        let identities =
            ProcessIdentityManager::with_reserved_block(block.start, block.end, records)
                .map_err(ProcessRegistrationError::ReservedBlock)?;
        Ok(Self {
            identities,
            reader,
            snapshotter,
            allocator,
        })
    }

    /// Shares the existing read-only kernel-coordinate lookup with enforcement.
    pub fn host_lookup(&self) -> HostProcessLookup {
        self.identities.host_lookup()
    }
}

impl<R, S: ProcessTreeSnapshotter, E> ProcessService<R, S, E> {
    /// Observes and registers a process tree using this service's sources and ID allocator.
    /// Already registered facts remain available if a later observation fails.
    pub fn observe_tree(
        &mut self,
        root: &ProcessObservation,
    ) -> Result<ObservedProcessTree, ProcessTreeObservationError<S::Error, E>> {
        self.identities
            .observe_tree(root, &self.snapshotter, self.allocator.as_mut())
    }
}

impl<R, S, E> ProcessIdentityLookup for ProcessService<R, S, E> {
    fn record(&self, identity: ProcessIdentity) -> Option<&ProcessRecord> {
        self.identities.record(identity)
    }
    fn lookup(
        &self,
        observation: &ProcessObservation,
    ) -> Result<Option<ProcessIdentity>, ProcessIdentityError> {
        self.identities.lookup(observation)
    }
    fn active_host_pid(&self, pid: u32) -> Option<ProcessIdentity> {
        self.identities.active_host_pid(pid)
    }
}

impl<R: ProcessIdentityReader, S, E> ProcessIdentityReader for ProcessService<R, S, E> {
    fn read_identity(&self, pid: u32) -> Result<ProcessObservation, IdentityLookupError> {
        self.reader.read_identity(pid)
    }

    fn read_task_process(
        &self,
        task_id: u32,
    ) -> Result<crate::TaskProcess, crate::TaskLookupError> {
        self.reader.read_task_process(task_id)
    }

    fn read_start_time_ticks(&self, pid: u32) -> Result<u64, String> {
        self.reader.read_start_time_ticks(pid)
    }
}

impl<R: ProcessIdentityReader, S, E> ProcessIdentityAccess for ProcessService<R, S, E> {
    type AllocationError = E;

    fn verified_active_process(&self, pid: u32) -> Result<Option<ProcessIdentity>, String> {
        let Some(process) = self.identities.active_host_pid(pid) else {
            return Ok(None);
        };
        let Some(host) = self
            .identities
            .record(process)
            .and_then(|record| record.host.as_ref())
        else {
            return Ok(None);
        };
        if host.pid != pid || host.start_time_ticks == 0 {
            return Ok(None);
        }
        let ticks = self.reader.read_start_time_ticks(pid)?;
        Ok((host.start_time_ticks == ticks).then_some(process))
    }

    fn register_observation(
        &mut self,
        observation: ProcessObservation,
    ) -> Result<ProcessResolution, ProcessRegistrationError<E>> {
        self.identities
            .register_observation(observation, self.allocator.as_mut())
    }
    fn mark_exited(&mut self, identity: ProcessIdentity) {
        self.identities.mark_exited(identity);
    }
}

impl<R: ProcessTargetResolver, S, E> ProcessTargetResolver for ProcessService<R, S, E> {
    fn read_container_identity(
        &self,
        host_pid: u32,
    ) -> Option<model_core::container::ContainerIdentity> {
        self.reader.read_container_identity(host_pid)
    }
    fn resolve_target(
        &self,
        selector: &ProcessSelector,
    ) -> Result<ProcessObservation, ProcessTargetError> {
        self.reader.resolve_target(selector)
    }
    fn verify_launch_target(
        &self,
        selector: &ProcessSelector,
        pidfd: BorrowedFd<'_>,
    ) -> Result<ProcessObservation, ProcessTargetError> {
        self.reader.verify_launch_target(selector, pidfd)
    }
}

impl<R: ProcessTargetResolver, S: ProcessTreeSnapshotter, E> crate::ProcessTargetObserver
    for ProcessService<R, S, E>
{
    type Error = crate::ProcessTargetObservationError<S::Error, E>;

    fn observe_target(
        &mut self,
        selector: &ProcessSelector,
        launch_pidfd: Option<BorrowedFd<'_>>,
    ) -> Result<crate::ObservedProcessTarget, Self::Error> {
        use crate::ProcessTargetObservationError as Error;
        // Recheck launch identity after preparation and use that observation as
        // the tree root, avoiding a second namespace-wide target lookup.
        let root = match launch_pidfd {
            Some(pidfd) => self.reader.verify_launch_target(selector, pidfd),
            None => self.reader.resolve_target(selector),
        }
        .map_err(Error::Target)?;
        let host_pid = root
            .host
            .as_ref()
            .ok_or_else(|| {
                Error::Target(ProcessTargetError::Resolution(
                    "root host PID is missing".into(),
                ))
            })?
            .pid;
        let container = self.reader.read_container_identity(host_pid);
        let tree = self.observe_tree(&root).map_err(Error::Tree)?;
        Ok(crate::ObservedProcessTarget {
            root,
            container,
            tree,
        })
    }
}
