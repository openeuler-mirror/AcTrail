//! Query and update capabilities for the single authoritative process service.

use process_identity_contracts::{ProcessIdentity, ProcessObservation, ProcessRecord};

use crate::{
    ProcessIdentityError, ProcessIdentityReader, ProcessRegistrationError, ProcessResolution,
};

/// Reads registered process facts without exposing the manager or its indexes.
pub trait ProcessIdentityLookup {
    /// Returns a registered record, including retained records for exited processes.
    fn record(&self, identity: ProcessIdentity) -> Option<&ProcessRecord>;
    /// Matches observed coordinates to one registered identity without changing state.
    /// Conflicting coordinate matches return an error rather than choosing a candidate.
    fn lookup(
        &self,
        observation: &ProcessObservation,
    ) -> Result<Option<ProcessIdentity>, ProcessIdentityError>;
    /// Returns the active index entry without reading the current process generation.
    fn active_host_pid(&self, pid: u32) -> Option<ProcessIdentity>;
}

/// Registers observations and applies exits to the same state used by readers.
pub trait ProcessIdentityAccess: ProcessIdentityLookup + ProcessIdentityReader {
    type AllocationError;

    /// Returns a cached identity only after its known host generation matches the source.
    /// Missing entries, unknown generations, and mismatches return `None` without mutation.
    /// Source failures return an error; no source read occurs without a usable cached entry.
    fn verified_active_process(&self, pid: u32) -> Result<Option<ProcessIdentity>, String>;

    /// Resolves or enriches an identity and replenishes its reserved ID range as needed.
    fn register_observation(
        &mut self,
        observation: ProcessObservation,
    ) -> Result<ProcessResolution, ProcessRegistrationError<Self::AllocationError>>;

    /// Removes active coordinates while retaining the record for historical correlation.
    fn mark_exited(&mut self, identity: ProcessIdentity);
}

impl ProcessIdentityLookup for crate::ProcessIdentityManager {
    fn record(&self, identity: ProcessIdentity) -> Option<&ProcessRecord> {
        self.record(identity)
    }
    fn lookup(
        &self,
        observation: &ProcessObservation,
    ) -> Result<Option<ProcessIdentity>, ProcessIdentityError> {
        self.lookup(observation)
    }
    fn active_host_pid(&self, pid: u32) -> Option<ProcessIdentity> {
        self.active_host_pid(pid)
    }
}
