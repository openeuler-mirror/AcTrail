//! Peer authorization and one-use launch permission admissions.

use super::*;

impl<A> DaemonServiceHost<A>
where
    A: AttachService,
{
    pub(super) fn consume_launch_admission(
        &mut self,
        peer: &PeerIdentity,
        command: &TrackAddCommand,
    ) -> Result<(), ControlError> {
        if !command.launch_mode {
            return Ok(());
        }
        let admission = self
            .pending_launch_admissions
            .remove(&peer.process)
            .ok_or_else(|| {
                ControlError::new(
                    "launch_admission",
                    "launch-mode track-add requires a matching daemon permission decision",
                )
            })?;
        if admission.track_add_request_id != command.request_id {
            return Err(ControlError::new(
                "launch_admission",
                format!(
                    "track-add request {} does not match admitted request {}",
                    command.request_id, admission.track_add_request_id
                ),
            ));
        }
        if admission.selected_profile_name != command.profile_name {
            return Err(ControlError::new(
                "launch_admission",
                format!(
                    "track-add profile {} does not match daemon-selected profile {}",
                    command.profile_name, admission.selected_profile_name
                ),
            ));
        }
        Ok(())
    }

    pub(super) fn prune_stale_launch_admissions(&mut self) {
        let identity_reader = ebpf_collector::procfs::ProcfsIdentityReader;
        self.pending_launch_admissions.retain(|process, _| {
            let Some(host) = process.host.as_ref() else {
                return false;
            };
            identity_reader
                .read_identity(host.pid)
                .is_ok_and(|current| {
                    current.host.as_ref().is_some_and(|current_host| {
                        current_host.start_time_ticks == host.start_time_ticks
                    })
                })
        });
    }

    pub(super) fn authorize_peer_command(
        &self,
        peer: &PeerIdentity,
        command: &ControlCommand,
        removed_trace: Option<model_core::ids::TraceId>,
    ) -> Result<(), ControlError> {
        match command {
            ControlCommand::ResolveLaunchPermissions(_)
            | ControlCommand::ResolveLaunchTlsPlan(_) => Ok(()),
            ControlCommand::TrackAdd(command) => peer.authorize_process_ref(&command.root),
            ControlCommand::Checkpoint(command) => self.authorize_checkpoint(peer, &command.action),
            ControlCommand::RegisterSeccompListener(command) => {
                peer.authorize_process_ref(&command.target)?;
                self.authorize_trace_owner(peer, command.trace_id)
            }
            ControlCommand::TrackRemove(_) => self.authorize_trace_owner(
                peer,
                removed_trace.ok_or_else(|| peer_error("track remove trace was not resolved"))?,
            ),
            ControlCommand::ReportTurnLifecycle(command) => {
                self.authorize_trace_owner(peer, command.trace_id)
            }
            ControlCommand::ReportUserInteraction(command) => {
                self.authorize_trace_owner(peer, command.trace_id)
            }
            ControlCommand::ReportWorkLifecycle(command) => {
                self.authorize_trace_owner(peer, command.trace_id)
            }
            ControlCommand::ReportSessionClosed(command) => {
                self.authorize_trace_owner(peer, command.trace_id)
            }
            ControlCommand::ListTraces(_) | ControlCommand::Doctor(_) => Ok(()),
            ControlCommand::FsmRebuild(_) => {
                if peer.is_trusted_host_root() {
                    Ok(())
                } else {
                    Err(peer_error("fsm administration requires a host root peer"))
                }
            }
            ControlCommand::PluginList(_)
            | ControlCommand::PluginStatus(_)
            | ControlCommand::PluginLoad(_)
            | ControlCommand::PluginUnload(_)
            | ControlCommand::PluginCommand(_)
            | ControlCommand::PluginConfigGet(_)
            | ControlCommand::PluginConfigValidate(_)
            | ControlCommand::PluginConfigUpdate(_) => {
                if peer.is_trusted_host_root() {
                    Ok(())
                } else {
                    Err(peer_error(
                        "plugin administration requires a host root peer",
                    ))
                }
            }
        }
    }

    pub(super) fn resolve_remove_trace_id(
        &self,
        peer: &PeerIdentity,
        selector: &TraceSelector,
    ) -> Result<model_core::ids::TraceId, ControlError> {
        if peer.is_trusted_host_root() {
            return resolve_trace_id(&self.wiring.trace_runtime, selector);
        }
        self.wiring
            .trace_runtime
            .list_trace_records()
            .into_iter()
            .filter(|trace| selector.matches(trace, None))
            .find_map(|trace| {
                let owner = self
                    .wiring
                    .trace_runtime
                    .get_trace(trace.trace_id)?
                    .owner
                    .as_ref()?;
                peer.authorize_trace_owner(trace.trace_id, owner)
                    .ok()
                    .map(|_| trace.trace_id)
            })
            .ok_or_else(|| peer_error("trace is not available to this peer"))
    }

    pub(super) fn authorize_trace_owner(
        &self,
        peer: &PeerIdentity,
        trace_id: model_core::ids::TraceId,
    ) -> Result<(), ControlError> {
        if peer.is_trusted_host_root() {
            return Ok(());
        }
        let owner = self
            .wiring
            .trace_runtime
            .get_trace(trace_id)
            .and_then(|entry| entry.owner.as_ref())
            .ok_or_else(|| peer_error(format!("trace {trace_id} has no live peer binding")))?;
        peer.authorize_trace_owner(trace_id, owner)
    }
}
