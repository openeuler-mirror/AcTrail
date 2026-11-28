//! Schedules launch preparation and retains the authorized owner until its reply is ready.

use control_contract::checkpoint::LaunchCheckpointConfig;
use trace_runtime::TraceOwnerPrincipal;

use super::*;

pub(super) struct PendingLaunch<T> {
    pub(super) operation: T,
    ticket: ReplyTicket,
    owner: Option<TraceOwnerPrincipal>,
    checkpoint: Option<LaunchCheckpointConfig>,
}

impl<A: AttachService> DaemonServiceHost<A> {
    pub(super) fn allocate_reply_ticket(&mut self) -> Result<ReplyTicket, ControlError> {
        self.next_reply_ticket = self
            .next_reply_ticket
            .checked_add(1)
            .ok_or_else(|| ControlError::new("reply_ticket", "reply ticket exhausted"))?;
        Ok(ReplyTicket::new(self.next_reply_ticket))
    }

    pub(super) fn ensure_admission_capacity(&self) -> Result<(), ControlError> {
        let active = self
            .wiring
            .trace_runtime
            .list_trace_records()
            .into_iter()
            .filter(|trace| !trace.lifecycle_state.is_terminal())
            .count()
            + self.pending_launches.len();
        let limit = usize::try_from(self.wiring.active_trace_max).map_err(|error| {
            ControlError::new(
                "active_trace_limit",
                format!("active_trace_max overflow: {error}"),
            )
        })?;
        if active >= limit {
            return Err(ControlError::new(
                "active_trace_limit",
                format!("active trace limit reached: {active}/{limit}"),
            ));
        }
        Ok(())
    }

    pub(super) fn handle_launch_request(
        &mut self,
        credentials: Option<PeerCredentials>,
        command: TrackAddCommand,
        pidfd: Option<OwnedFd>,
    ) -> ControlOutcome {
        match self.begin_launch_request(credentials, command, pidfd) {
            Ok(outcome) => outcome,
            Err(error) => ControlOutcome::Reply(Err(error)),
        }
    }

    fn begin_launch_request(
        &mut self,
        credentials: Option<PeerCredentials>,
        command: TrackAddCommand,
        pidfd: Option<OwnedFd>,
    ) -> Result<ControlOutcome, ControlError> {
        // Authorization and the single-use admission are consumed before preparation.
        // Completion uses the saved principal and never consumes admission a second time.
        let owner = match credentials {
            Some(credentials) => {
                let peer = PeerIdentity::resolve(credentials).map_err(|error| {
                    audit_peer_rejection(credentials, "track_add", &error);
                    error
                })?;
                peer.authorize_process_ref(&command.root)
                    .and_then(|()| self.consume_launch_admission(&peer, &command))
                    .map_err(|error| {
                        audit_peer_rejection(credentials, "track_add", &error);
                        error
                    })?;
                Some(peer.principal.trace_owner())
            }
            None => None,
        };
        if command.checkpoint.is_some() && self.checkpoint.is_none() {
            return Err(checkpoint::checkpoint_disabled());
        }
        self.ensure_admission_capacity()?;
        let pidfd = pidfd.ok_or_else(|| {
            ControlError::new(
                "launch_pidfd",
                "launch-mode track-add requires an SCM_RIGHTS pidfd",
            )
        })?;
        let ticket = self.allocate_reply_ticket()?;
        let checkpoint = command.checkpoint.clone();
        let step = self.wiring.attach_service.begin_launch(
            &mut self.wiring.trace_runtime,
            command,
            pidfd,
        )?;
        match step {
            LaunchAttachmentStep::Waiting(operation) => {
                self.pending_launches.push(PendingLaunch {
                    operation,
                    ticket,
                    owner,
                    checkpoint,
                });
                Ok(ControlOutcome::Later(ticket))
            }
            LaunchAttachmentStep::Ready(added) => {
                Ok(self.finish_launch(added, owner, checkpoint, ticket))
            }
        }
    }

    pub(super) fn drain_launches(&mut self) {
        // Take one scheduling turn per operation. New lookups yield to the socket loop.
        let pending = std::mem::take(&mut self.pending_launches);
        for PendingLaunch {
            operation,
            ticket,
            owner,
            checkpoint,
        } in pending
        {
            let result = self
                .wiring
                .attach_service
                .advance_launch(&mut self.wiring.trace_runtime, operation);
            let outcome = match result {
                Ok(LaunchAttachmentStep::Waiting(operation)) => {
                    self.pending_launches.push(PendingLaunch {
                        operation,
                        ticket,
                        owner,
                        checkpoint,
                    });
                    continue;
                }
                Ok(LaunchAttachmentStep::Ready(added)) => {
                    self.finish_launch(added, owner, checkpoint, ticket)
                }
                Err(error) => ControlOutcome::Reply(Err(error)),
            };
            if let ControlOutcome::Reply(reply) = outcome {
                self.finished_launches.push((ticket, reply));
            }
        }
    }

    fn finish_launch(
        &mut self,
        added: TrackAddReply,
        owner: Option<TraceOwnerPrincipal>,
        checkpoint: Option<LaunchCheckpointConfig>,
        ticket: ReplyTicket,
    ) -> ControlOutcome {
        if let Some(owner) = owner {
            if let Err(error) = self
                .wiring
                .trace_runtime
                .bind_trace_owner(added.trace_id, owner)
            {
                return ControlOutcome::Reply(Err(ControlError::new(
                    "bind_trace_owner",
                    format!("{error:?}"),
                )));
            }
        }
        match checkpoint {
            Some(config) => self.start_checkpoint_launch_with_ticket(added, config, ticket),
            None => ControlOutcome::Reply(Ok(ControlReply::TrackAdded(added))),
        }
    }
}
