//! Process-tree observations after logical identity registration.

use process_identity_contracts::{ProcessIdentity, ProcessRecord};
use std::time::SystemTime;

/// A scanned descendant and its observed parent, expressed as internal process IDs.
#[derive(Debug)]
pub struct ObservedProcess {
    pub identity: ProcessIdentity,
    /// Absent when the scan could not observe this descendant's parent.
    pub parent: Option<ProcessIdentity>,
}

/// Registered observations collected during one scan, rather than an atomic snapshot.
#[derive(Debug)]
pub struct ObservedProcessTree {
    pub root_identity: ProcessIdentity,
    pub captured_at: SystemTime,
    pub root_working_directory: Option<String>,
    /// Descendants in source order. The root is represented by `root_identity`.
    pub descendants: Vec<ObservedProcess>,
    /// Latest records for every observed identity and parent, deduplicated by identity.
    /// Includes unchanged identities: registration does not imply durable storage.
    pub process_records: Vec<ProcessRecord>,
    /// Indicates missing parent observations, without promising scan completeness.
    pub has_unresolved_parents: bool,
}
