//! Register process observations and replenish exhausted identity ranges.

use process_identity_contracts::ProcessObservation;

use crate::{ProcessIdAllocator, ProcessIdentityError, ProcessIdentityManager, ProcessResolution};

/// Identifies which part of process registration failed.
#[derive(Debug)]
pub enum ProcessRegistrationError<E> {
    Identity(ProcessIdentityError),
    Allocation(E),
    ReservedBlock(ProcessIdentityError),
}

impl ProcessIdentityManager {
    /// Registers an observation, reserving another ID range only when needed.
    ///
    /// Existing identities and enrichment use the same indexes as live events.
    /// Allocation failure leaves the exhausted range in place for a later retry.
    /// Identity conflicts retain the conflict semantics of `resolve_or_create`.
    pub fn register_observation<A: ProcessIdAllocator + ?Sized>(
        &mut self,
        observation: ProcessObservation,
        allocator: &mut A,
    ) -> Result<ProcessResolution, ProcessRegistrationError<A::Error>> {
        match self.resolve_or_create(observation.clone()) {
            Ok(resolution) => Ok(resolution),
            Err(ProcessIdentityError::IdBlockExhausted) => {
                let block = allocator
                    .reserve_block()
                    .map_err(ProcessRegistrationError::Allocation)?;
                self.install_reserved_block(block.start, block.end)
                    .map_err(ProcessRegistrationError::ReservedBlock)?;
                self.resolve_or_create(observation)
                    .map_err(ProcessRegistrationError::Identity)
            }
            Err(error) => Err(ProcessRegistrationError::Identity(error)),
        }
    }
}
