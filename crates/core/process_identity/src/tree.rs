//! Observe process trees and register their identities in the shared process registry.

use std::collections::BTreeMap;

use process_identity_contracts::{ProcessIdentity, ProcessObservation, ProcessRecord};
use process_tree_snapshot_contract::registered::{ObservedProcess, ObservedProcessTree};
use process_tree_snapshot_contract::snapshot::ProcessTreeSnapshotter;

use crate::{ProcessIdAllocator, ProcessIdentityManager, ProcessRegistrationError};

#[derive(Debug)]
pub enum ProcessTreeObservationError<S, A> {
    Snapshot(S),
    Registration(ProcessRegistrationError<A>),
}

impl ProcessIdentityManager {
    /// Scans a target's process tree and registers the observed identities and parents.
    ///
    /// Uses the same authoritative identities as live event registration and replenishes
    /// exhausted ID ranges through `allocator`. The source may observe processes exiting
    /// during the scan. Successful observations remain registered if a later step fails.
    /// The result contains process facts only. Callers decide trace membership separately.
    pub fn observe_tree<S: ProcessTreeSnapshotter, A: ProcessIdAllocator + ?Sized>(
        &mut self,
        root: &ProcessObservation,
        source: &S,
        allocator: &mut A,
    ) -> Result<ObservedProcessTree, ProcessTreeObservationError<S::Error, A::Error>> {
        let mut process_records = BTreeMap::new();
        let root_identity = self
            .register_tree_observation(root.clone(), allocator, &mut process_records)
            .map_err(ProcessTreeObservationError::Registration)?;
        let snapshot = source
            .snapshot(root)
            .map_err(ProcessTreeObservationError::Snapshot)?;
        let root_working_directory = snapshot.root_working_directory().map(str::to_owned);
        let mut descendants = Vec::new();
        let mut has_unresolved_parents = false;

        // Resolve both ends of every observed relation before exposing it to callers.
        for process in snapshot.processes {
            let identity = self
                .register_tree_observation(process.identity, allocator, &mut process_records)
                .map_err(ProcessTreeObservationError::Registration)?;
            if identity == root_identity {
                continue;
            }
            let parent = match process.parent {
                Some(observation) => Some(
                    self.register_tree_observation(observation, allocator, &mut process_records)
                        .map_err(ProcessTreeObservationError::Registration)?,
                ),
                None => {
                    has_unresolved_parents = true;
                    None
                }
            };
            descendants.push(ObservedProcess { identity, parent });
        }

        Ok(ObservedProcessTree {
            root_identity,
            captured_at: snapshot.captured_at,
            root_working_directory,
            descendants,
            process_records: process_records.into_values().collect(),
            has_unresolved_parents,
        })
    }

    fn register_tree_observation<A: ProcessIdAllocator + ?Sized>(
        &mut self,
        observation: ProcessObservation,
        allocator: &mut A,
        process_records: &mut BTreeMap<ProcessIdentity, ProcessRecord>,
    ) -> Result<ProcessIdentity, ProcessRegistrationError<A::Error>> {
        let resolution = self.register_observation(observation, allocator)?;
        if (resolution.enriched || !process_records.contains_key(&resolution.identity))
            && let Some(record) = self.record(resolution.identity)
        {
            process_records.insert(record.identity, record.clone());
        }
        Ok(resolution.identity)
    }
}
