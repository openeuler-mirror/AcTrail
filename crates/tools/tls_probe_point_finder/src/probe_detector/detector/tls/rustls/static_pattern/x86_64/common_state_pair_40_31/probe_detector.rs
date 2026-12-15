use crate::probe_detector::contract::detector::{DetectorConfigError, ProbeDetectorConfig};
use crate::probe_detector::detector::tls::rustls::static_pattern::{
    PatternPairProbeDetector, StaticPatternSpec,
};
use crate::probe_detector::detector::tls::rustls::{
    RUNTIME_BUFFER_PLAINTEXT_SYMBOL, RUNTIME_TAKE_RECEIVED_PLAINTEXT_SYMBOL,
};

use super::CommonStatePair4031ProbeDetectorConfig;
use super::verified_targets::verified_targets;

pub(crate) struct CommonStatePair4031ProbeDetector {
    pair: PatternPairProbeDetector,
}

impl CommonStatePair4031ProbeDetector {
    const BUFFER_PATTERN: &[u8] = &[
        0x48, 0x83, 0xec, 0x38, 0x48, 0x89, 0x7c, 0x24, 0x08, 0x48, 0x89, 0x34, 0x24, 0x48, 0x89,
        0x54, 0x24, 0x10, 0xe8, 0x49, 0xda, 0xff, 0xff, 0x48, 0x8b, 0x34, 0x24, 0x48, 0x8b, 0x7c,
        0x24, 0x08, 0x48, 0x8b, 0x4c, 0x24, 0x10, 0x48, 0x8b, 0x06,
    ];
    const TAKE_PATTERN: &[u8] = &[
        0x48, 0x83, 0xec, 0x68, 0x48, 0x89, 0x7c, 0x24, 0x08, 0x48, 0x89, 0x74, 0x24, 0x10, 0xc6,
        0x44, 0x24, 0x57, 0x00, 0xc6, 0x44, 0x24, 0x57, 0x01, 0x48, 0x81, 0xc7, 0x2c, 0x03, 0x00,
        0x00,
    ];

    pub(crate) fn try_new(
        config: CommonStatePair4031ProbeDetectorConfig,
    ) -> Result<Self, DetectorConfigError> {
        config.validate()?;
        let pair = PatternPairProbeDetector::new(
            "x86_64-rustls-common-state-pair-40-31",
            "x86_64",
            [
                StaticPatternSpec {
                    pattern_id: "x86_64-rustls-common-state-buffer-plaintext-entry-40",
                    symbol: RUNTIME_BUFFER_PLAINTEXT_SYMBOL,
                    bytes: Self::BUFFER_PATTERN,
                },
                StaticPatternSpec {
                    pattern_id: "x86_64-rustls-common-state-take-received-plaintext-entry-31",
                    symbol: RUNTIME_TAKE_RECEIVED_PLAINTEXT_SYMBOL,
                    bytes: Self::TAKE_PATTERN,
                },
            ],
            verified_targets()?,
        )
        .require_verified_identity()?;
        Ok(Self { pair })
    }

    pub(crate) fn into_pattern_pair(self) -> PatternPairProbeDetector {
        self.pair
    }
}
