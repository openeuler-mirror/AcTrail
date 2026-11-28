//! Share the no-retention backend's process ID sequence with its allocation port.

use std::cell::Cell;
use std::rc::Rc;

use process_identity_contracts::ProcessIdAllocator;
use storage_core::StorageError;

pub(super) struct NoOpProcessIdAllocator {
    pub(super) next_process_id: Rc<Cell<u64>>,
    pub(super) block_size: u64,
}

impl ProcessIdAllocator for NoOpProcessIdAllocator {
    type Error = StorageError;

    fn reserve_block(&mut self) -> Result<std::ops::Range<u64>, Self::Error> {
        if self.block_size == 0 {
            return Err(StorageError::new(
                "process_id_range",
                "range must not be empty",
            ));
        }
        let start = self.next_process_id.get();
        let end = start.checked_add(self.block_size).ok_or_else(|| {
            StorageError::new("process_id_range", "process identity range exhausted")
        })?;
        self.next_process_id.set(end);
        Ok(start..end)
    }
}
