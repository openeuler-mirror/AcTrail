//! Persists trace admission and prepared resource bindings in one storage transaction.

use crate::services::resource_profiling::ScopePersistenceAdapter;
use attach_runtime::contracts::{AdmissionPersistence, AttachmentError};
use resource_profiling::contracts::ResourceBindingRecords;
use resource_profiling::model::cgroup_v1_binding::CgroupV1Binding;
use resource_profiling::model::cgroup_v2_binding::CgroupV2Binding;
use storage_core::{StorageBackend, StorageError};
use trace_runtime::contracts::{TraceAdmissionRecords, TraceAdmissionRepository};

impl AdmissionPersistence for ScopePersistenceAdapter<'_> {
    fn persist_admission(
        &mut self,
        records: TraceAdmissionRecords,
        bindings: ResourceBindingRecords,
    ) -> Result<(), AttachmentError> {
        StorageTraceAdmission::new(self.storage, bindings.v2, bindings.v1)
            .persist(records)
            .map_err(|error| AttachmentError::new(error.stage, error.message))
    }

    fn persist_failed_trace(
        &mut self,
        trace: &model_core::trace::TraceRecord,
    ) -> Result<(), AttachmentError> {
        recording_runtime::RecordingWriter::new(self.storage)
            .persist_trace_state(recording_runtime::TraceStateRecord::new(trace.clone()))
            .map_err(|error| AttachmentError::new(error.stage, error.message))
    }
}

pub(super) struct StorageTraceAdmission<'a> {
    storage: &'a mut dyn StorageBackend,
    v2_binding: Option<CgroupV2Binding>,
    v1_binding: Option<CgroupV1Binding>,
}

impl<'a> StorageTraceAdmission<'a> {
    pub(super) fn new(
        storage: &'a mut dyn StorageBackend,
        v2_binding: Option<CgroupV2Binding>,
        v1_binding: Option<CgroupV1Binding>,
    ) -> Self {
        Self {
            storage,
            v2_binding,
            v1_binding,
        }
    }
}

impl TraceAdmissionRepository for StorageTraceAdmission<'_> {
    type Error = StorageError;

    fn persist(&mut self, records: TraceAdmissionRecords) -> Result<(), StorageError> {
        let transaction = self.storage.begin()?;
        let result = (|| {
            for record in records.processes {
                self.storage.upsert_process_record(record)?;
            }
            self.storage.create_trace(records.trace)?;
            for membership in records.memberships {
                self.storage.upsert_membership(membership)?;
            }
            if let Some(binding) = &self.v1_binding {
                self.storage.create_cgroup_v1_binding(binding)?;
            }
            if let Some(binding) = &self.v2_binding {
                self.storage.create_cgroup_v2_binding(binding.clone())?;
            }
            Ok(())
        })();
        match result {
            Ok(()) => transaction.commit(),
            Err(error) => {
                transaction.rollback()?;
                Err(error)
            }
        }
    }
}
