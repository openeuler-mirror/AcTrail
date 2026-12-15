use crate::probe_detector::contract::detector::{DetectorConfigError, ProbeDetectorConfig};

use super::verified_targets::verified_targets;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct CommonStatePair4031ProbeDetectorConfig {}

impl ProbeDetectorConfig for CommonStatePair4031ProbeDetectorConfig {
    fn validate(&self) -> Result<(), DetectorConfigError> {
        verified_targets().map(|_| ())
    }
}
