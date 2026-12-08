//! One lookup's result channel and pollable completion, independent of other jobs.

use super::LaunchPlanLookupOutcome;
use control_contract::reply::{ControlError, LaunchTlsPlanReply};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

pub(in crate::services::tls_sync) struct LaunchPlanLookup {
    result: Receiver<LaunchPlanLookupOutcome>,
    completion: UnixStream,
}

pub(super) struct LaunchPlanResponse {
    sender: Sender<LaunchPlanLookupOutcome>,
    // The sole writer is dropped after send, so HUP also reports worker failure.
    _completion: Option<UnixStream>,
}

impl LaunchPlanResponse {
    pub(super) fn blocking(sender: Sender<LaunchPlanLookupOutcome>) -> Self {
        Self {
            sender,
            _completion: None,
        }
    }

    pub(super) fn send(self, outcome: LaunchPlanLookupOutcome) {
        let _ = self.sender.send(outcome);
    }
}

impl LaunchPlanLookup {
    pub(super) fn channel() -> Result<(LaunchPlanResponse, Self), ControlError> {
        let (reader, writer) = UnixStream::pair()
            .map_err(|error| ControlError::new("tls_sync_plan_worker", error.to_string()))?;
        let (sender, result) = mpsc::channel();
        Ok((
            LaunchPlanResponse {
                sender,
                _completion: Some(writer),
            },
            Self {
                result,
                completion: reader,
            },
        ))
    }

    pub(in crate::services::tls_sync) fn poll_fd(&self) -> RawFd {
        self.completion.as_raw_fd()
    }

    pub(in crate::services::tls_sync) fn try_result(
        &self,
    ) -> Result<Option<LaunchTlsPlanReply>, ControlError> {
        match self.result.try_recv() {
            Ok(outcome) => outcome.reply.map(Some),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(ControlError::new(
                "tls_sync_plan_worker",
                "TLS plan resolver stopped before returning the launch plan",
            )),
        }
    }
}
