//! Resolve namespace process targets and verify received launch pidfds through procfs.

use std::os::fd::{AsRawFd, BorrowedFd};

use model_core::process::{
    HostProcessCoordinates, NamespaceProcessCoordinates, ProcessObservation,
};
use process_identity::{ProcessSelector, ProcessTargetError, ProcessTargetResolver};

use super::{ProcfsIdentityReader, read_nspid_last, read_pid_namespace, read_stat};

impl ProcessTargetResolver for ProcfsIdentityReader {
    fn read_container_identity(
        &self,
        host_pid: u32,
    ) -> Option<model_core::container::ContainerIdentity> {
        super::read_container_identity(host_pid)
    }
    fn resolve_target(
        &self,
        selector: &ProcessSelector,
    ) -> Result<ProcessObservation, ProcessTargetError> {
        let ProcessSelector {
            namespace_pid,
            pid_namespace,
        } = selector;
        if pid_namespace.as_str() == "unknown" {
            return Err(ProcessTargetError::Resolution(
                "pid namespace is unknown; namespaced PID cannot be resolved".to_string(),
            ));
        }

        // Match both namespace and its local PID before reading host generation data.
        let mut matches = Vec::new();
        for entry in std::fs::read_dir("/proc")
            .map_err(|error| ProcessTargetError::Resolution(error.to_string()))?
        {
            let entry = entry.map_err(|error| ProcessTargetError::Resolution(error.to_string()))?;
            let Ok(host_pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            if read_pid_namespace(host_pid) != *pid_namespace {
                continue;
            }
            if read_nspid_last(host_pid).ok().flatten() != Some(*namespace_pid) {
                continue;
            }
            let Ok(stat) = read_stat(host_pid) else {
                continue;
            };
            matches.push(
                ProcessObservation::host(HostProcessCoordinates::new(
                    stat.pid,
                    stat.start_time_ticks,
                ))
                .with_namespace(NamespaceProcessCoordinates::new(
                    pid_namespace.clone(),
                    *namespace_pid,
                    stat.start_time_ticks,
                )),
            );
        }

        match matches.as_slice() {
            [identity] => Ok(identity.clone()),
            [] => Err(ProcessTargetError::Resolution(format!(
                "no host process matched namespace pid {} in {}",
                namespace_pid,
                pid_namespace.as_str(),
            ))),
            _ => Err(ProcessTargetError::Resolution(format!(
                "multiple host processes matched namespace pid {} in {}",
                namespace_pid,
                pid_namespace.as_str(),
            ))),
        }
    }

    fn verify_launch_target(
        &self,
        selector: &ProcessSelector,
        pidfd: BorrowedFd<'_>,
    ) -> Result<ProcessObservation, ProcessTargetError> {
        // fdinfo reports the PID in this procfs mount's namespace, matching the
        // coordinates used by /proc/<pid>. Read only the process named by pidfd.
        let pid = self.read_pidfd_target(pidfd)?;
        if selector.pid_namespace.as_str() == "unknown"
            || read_pid_namespace(pid) != selector.pid_namespace
            || read_nspid_last(pid).ok().flatten() != Some(selector.namespace_pid)
        {
            return Err(ProcessTargetError::LaunchDescriptor(format!(
                "received pidfd target {pid} does not match namespace pid {} in {}",
                selector.namespace_pid,
                selector.pid_namespace.as_str(),
            )));
        }
        let stat = read_stat(pid).map_err(|error| {
            ProcessTargetError::LaunchDescriptor(format!(
                "read received pidfd target {pid}: {error:?}"
            ))
        })?;
        // Recheck after reading procfs so a reaped target cannot be replaced by
        // another process that has reused its numeric PID during these reads.
        let current_pid = self.read_pidfd_target(pidfd)?;
        if current_pid != pid {
            return Err(ProcessTargetError::LaunchDescriptor(format!(
                "received pidfd target changed from {pid} to {current_pid}"
            )));
        }
        Ok(
            ProcessObservation::host(HostProcessCoordinates::new(stat.pid, stat.start_time_ticks))
                .with_namespace(NamespaceProcessCoordinates::new(
                    selector.pid_namespace.clone(),
                    selector.namespace_pid,
                    stat.start_time_ticks,
                )),
        )
    }
}

impl ProcfsIdentityReader {
    fn read_pidfd_target(&self, pidfd: BorrowedFd<'_>) -> Result<u32, ProcessTargetError> {
        let path = format!("/proc/self/fdinfo/{}", pidfd.as_raw_fd());
        let fdinfo = std::fs::read_to_string(&path).map_err(|error| {
            ProcessTargetError::LaunchDescriptor(format!(
                "read received pidfd metadata {path}: {error}"
            ))
        })?;
        fdinfo
            .lines()
            .find_map(|line| line.strip_prefix("Pid:"))
            .map(str::trim)
            .ok_or_else(|| {
                ProcessTargetError::LaunchDescriptor(
                    "received descriptor is not a pidfd with a Pid field".to_string(),
                )
            })?
            .parse::<u32>()
            .map_err(|error| {
                ProcessTargetError::LaunchDescriptor(format!(
                    "parse received pidfd target PID: {error}"
                ))
            })
    }
}
