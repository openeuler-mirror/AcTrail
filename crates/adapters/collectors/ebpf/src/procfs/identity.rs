//! Reads task coordinates and process generations from procfs.

use super::{ProcfsIdentityReader, read_nspid_last, read_pid_namespace, read_stat};
use model_core::process::{
    HostProcessCoordinates, NamespaceProcessCoordinates, ProcessObservation,
};
use process_identity::{IdentityLookupError, ProcessIdentityReader, TaskLookupError, TaskProcess};

impl ProcessIdentityReader for ProcfsIdentityReader {
    fn read_identity(&self, pid: u32) -> Result<ProcessObservation, IdentityLookupError> {
        let stat = read_stat(pid)?;
        let pid_namespace = read_pid_namespace(pid);
        Ok(
            ProcessObservation::host(HostProcessCoordinates::new(stat.pid, stat.start_time_ticks))
                .with_namespace(NamespaceProcessCoordinates::new(
                    pid_namespace,
                    read_nspid_last(pid).ok().flatten().unwrap_or(stat.pid),
                    stat.start_time_ticks,
                )),
        )
    }
    fn read_start_time_ticks(&self, process_pid: u32) -> Result<u64, String> {
        let raw = std::fs::read_to_string(format!("/proc/{process_pid}/stat"))
            .map_err(|error| format!("cannot read stat for process {process_pid}: {error}"))?;
        let start_time_ticks = raw
            .rfind(')')
            .and_then(|close_paren| raw.get(close_paren + 2..))
            .and_then(|remainder| remainder.split_whitespace().nth(19))
            .ok_or_else(|| format!("missing start time for process {process_pid}"))?
            .parse::<u64>()
            .map_err(|error| format!("parse start time for process {process_pid}: {error}"))?;
        Ok(start_time_ticks)
    }

    fn read_task_process(&self, task_id: u32) -> Result<TaskProcess, TaskLookupError> {
        let raw = std::fs::read_to_string(format!("/proc/{task_id}/status")).map_err(|error| {
            if super::proc_entry_gone(&error) {
                TaskLookupError::NotFound { task_id }
            } else {
                TaskLookupError::Task(format!("cannot read status for task {task_id}: {error}"))
            }
        })?;
        let mut process_pid = None;
        let mut parent_pid = None;
        for line in raw.lines() {
            if process_pid.is_none()
                && let Some(value) = line.strip_prefix("Tgid:")
            {
                process_pid = Some(value.trim().parse::<u32>().map_err(|error| {
                    TaskLookupError::Task(format!("parse Tgid for task {task_id}: {error}"))
                })?);
            } else if parent_pid.is_none()
                && let Some(value) = line.strip_prefix("PPid:")
            {
                parent_pid = Some(value.trim().parse::<u32>().map_err(|error| {
                    TaskLookupError::Parent(format!("parse PPid for task {task_id}: {error}"))
                })?);
            }
            if process_pid.is_some() && parent_pid.is_some() {
                break;
            }
        }
        Ok(TaskProcess {
            process_pid: process_pid
                .ok_or_else(|| TaskLookupError::Task(format!("missing Tgid for task {task_id}")))?,
            parent_pid: parent_pid.ok_or_else(|| {
                TaskLookupError::Parent(format!("missing PPid for task {task_id}"))
            })?,
        })
    }
}
