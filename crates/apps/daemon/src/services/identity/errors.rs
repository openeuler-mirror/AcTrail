//! Convert process component failures into request-local control errors.

use control_contract::reply::ControlError;
use process_identity::ProcessRegistrationError;
use storage_core::StorageError;

pub(crate) struct ProcessErrorMapper;

impl ProcessErrorMapper {
    pub(crate) fn registration_error(
        error: ProcessRegistrationError<StorageError>,
        identity_stage: &'static str,
        block_stage: &'static str,
    ) -> ControlError {
        match error {
            ProcessRegistrationError::Identity(error) => {
                ControlError::new(identity_stage, format!("{error:?}"))
            }
            ProcessRegistrationError::Allocation(error) => {
                ControlError::new(error.stage, error.message)
            }
            ProcessRegistrationError::ReservedBlock(error) => {
                ControlError::new(block_stage, format!("{error:?}"))
            }
        }
    }
}
