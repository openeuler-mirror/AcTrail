//! Reserve process identity ranges through the existing shared SQLite connection.

use process_identity_contracts::ProcessIdAllocator;
use storage_core::StorageError;

use crate::SqliteStorage;

pub(super) struct SqliteProcessIdAllocator {
    pub(super) storage: SqliteStorage,
    pub(super) block_size: u64,
}

impl ProcessIdAllocator for SqliteProcessIdAllocator {
    type Error = StorageError;

    fn reserve_block(&mut self) -> Result<std::ops::Range<u64>, Self::Error> {
        self.storage
            .reserve_process_id_block(self.block_size)
            .map(|(start, end)| start..end)
            .map_err(|error| StorageError::new("reserve_process_id_block", error.to_string()))
    }
}
