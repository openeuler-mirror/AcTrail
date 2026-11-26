//! Process identity observation interface and lookup errors.

use process_identity_contracts::ProcessObservation;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IdentityLookupError {
    NotFound { pid: u32 },
    PermissionDenied { pid: u32 },
    Incomplete { pid: u32, detail: String },
}

pub trait ProcessIdentityReader {
    fn read_identity(&self, pid: u32) -> Result<ProcessObservation, IdentityLookupError>;

    /// Resolves an observer-visible task ID to its process and parent process IDs.
    /// These coordinates describe the observation, not registered logical identities.
    fn read_task_process(&self, task_id: u32) -> Result<TaskProcess, TaskLookupError>;

    /// Reads the current process generation in clock ticks without namespace enrichment.
    /// Missing, unreadable, or malformed observations return an error.
    fn read_start_time_ticks(&self, pid: u32) -> Result<u64, String>;
}

/// Process coordinates observed for a thread in the source's PID namespace.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TaskProcess {
    /// Thread group leader PID, which may differ from the requested task ID.
    pub process_pid: u32,
    /// Parent process PID observed with the thread group leader PID.
    pub parent_pid: u32,
}

/// Identifies whether task resolution failed for the task or its parent coordinate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TaskLookupError {
    NotFound { task_id: u32 },
    Task(String),
    Parent(String),
}

/// Checks whether known host coordinates have exited or been replaced.
pub trait ProcessLiveness {
    /// Returns true only when disappearance or generation replacement is confirmed.
    /// Inaccessible procfs entries and unknown generations remain observable.
    fn process_is_gone(&self, host: &process_identity_contracts::HostProcessCoordinates) -> bool;
}
