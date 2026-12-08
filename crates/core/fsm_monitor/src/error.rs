//! Errors returned by the FSM monitor core.

use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FsmError {
    pub stage: String,
    pub message: String,
}

impl FsmError {
    pub fn new(stage: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            stage: stage.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for FsmError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.stage, self.message)
    }
}

impl std::error::Error for FsmError {}
