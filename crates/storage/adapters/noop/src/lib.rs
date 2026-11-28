//! Discarding observation storage with no retained history.

mod backend;
mod process_allocation;
mod resource_state;
mod storage;
mod transaction;

pub use storage::NoOpStorage;

mod cgroup_v1_binding;
mod cgroup_v2_binding;
