//! Viewer application package skeleton.

pub(crate) mod command;
mod fsm;
pub(crate) mod storage;
pub(crate) mod table;

pub use command::{RowLimit, StorageCommand, ViewInvocation, ViewRequest, parse_invocation};
pub use fsm::{FsmInvocation, run_fsm};
pub use storage::render_storage_view;
mod host_resources;

mod resource_source;
mod workload_resources;
