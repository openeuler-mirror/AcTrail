use crate::elf::ElfImage;
use crate::probe_detector::contract::detector::{DetectorConfigError, ProbeDetectorConfig};
use crate::probe_detector::detector::tls::rustls::layout::LayoutCode;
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
        0x54, 0x24, 0x10, 0xe8,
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
            verified_targets(),
        )
        .with_layout_check(verify_layout);
        Ok(Self { pair })
    }

    pub(crate) fn into_pattern_pair(self) -> PatternPairProbeDetector {
        self.pair
    }
}

// Both call rel32 and RIP-relative LEA use the end of the displacement as PC.
fn relative_target(entry: u64, body: &[u8], at: usize) -> Option<u64> {
    let next = at.checked_add(4)?;
    let displacement = i32::from_le_bytes(body.get(at..next)?.try_into().ok()?);
    entry
        .checked_add(next as u64)?
        .checked_add_signed(i64::from(displacement))
}

fn verify_layout(image: &ElfImage, buffer: u64, take: u64) -> Option<()> {
    let code = LayoutCode::new(image)?;
    let send = code.function(buffer)?;
    let receive = code.function(take)?;

    // The entry saves self, OutboundChunks and the limit. After flushing
    // self+0x308 it copies all four words, passes the stack copy and returns
    // the accepted count from the helper that tests may_send at self+0x336.
    let flush = code.function(relative_target(buffer, send, 19)?)?;
    if !flush.starts_with(&[
        0x48, 0x83, 0xec, 0x58, 0x48, 0x89, 0xfe, 0x48, 0x89, 0x74, 0x24, 0x08, 0x48, 0x81, 0xc6,
        0x08, 0x03, 0, 0,
    ]) || !send.get(23..)?.starts_with(&[
        0x48, 0x8b, 0x34, 0x24, 0x48, 0x8b, 0x7c, 0x24, 0x08, 0x48, 0x8b, 0x4c, 0x24, 0x10, 0x48,
        0x8b, 0x06, 0x48, 0x89, 0x44, 0x24, 0x18, 0x48, 0x8b, 0x46, 0x08, 0x48, 0x89, 0x44, 0x24,
        0x20, 0x48, 0x8b, 0x46, 0x10, 0x48, 0x89, 0x44, 0x24, 0x28, 0x48, 0x8b, 0x46, 0x18, 0x48,
        0x89, 0x44, 0x24, 0x30, 0x48, 0x8d, 0x74, 0x24, 0x18, 0x31, 0xd2, 0xe8,
    ]) || !send.get(84..)?.starts_with(&[0x48, 0x83, 0xc4, 0x38, 0xc3])
    {
        return None;
    }
    let buffer_helper = code.function(relative_target(buffer, send, 80)?)?;
    if !buffer_helper.starts_with(&[
        0x48, 0x81, 0xec, 0x88, 0, 0, 0, 0x48, 0x89, 0x0c, 0x24, 0x48, 0x89, 0x74, 0x24, 0x08,
        0x48, 0x89, 0x7c, 0x24, 0x10, 0x88, 0xd0, 0x88, 0x44, 0x24, 0x1f, 0xf6, 0x87, 0x36, 0x03,
        0, 0, 0x01,
    ]) {
        return None;
    }

    // Reset the key-update counter, then copy the three-word Payload into
    // the converter and append the result to the queue at self+0x50.
    if *receive.get(31)? != 0xe8
        || code.function(relative_target(take, receive, 32)?)? != [0xc6, 0x47, 0x02, 0x20, 0xc3]
        || receive.get(36..38)? != [0xeb, 0x19]
        || !receive.get(63..)?.starts_with(&[
            0x48, 0x8b, 0x44, 0x24, 0x10, 0x48, 0x8b, 0x4c, 0x24, 0x08, 0x48, 0x83, 0xc1, 0x50,
            0x48, 0x89, 0x0c, 0x24, 0xc6, 0x44, 0x24, 0x57, 0, 0x48, 0x8b, 0x48, 0x10, 0x48, 0x89,
            0x4c, 0x24, 0x40, 0x0f, 0x10, 0, 0x0f, 0x29, 0x44, 0x24, 0x30, 0x48, 0x8d, 0x05,
        ])
        || !receive.get(110..)?.starts_with(&[
            0x48, 0x8d, 0x7c, 0x24, 0x18, 0x48, 0x8d, 0x74, 0x24, 0x30, 0xff, 0xd0, 0xeb, 0, 0x48,
            0x8b, 0x3c, 0x24, 0x48, 0x8d, 0x74, 0x24, 0x18, 0xe8,
        ])
    {
        return None;
    }
    code.function(relative_target(take, receive, 134)?)?;
    let convert = code.function(relative_target(take, receive, 106)?)?;
    // Borrowed payload: tag -1 selects pointer and length at +8 and +16.
    (convert.get(26..42)?
        == [
            0x48, 0x83, 0x3e, 0xff, 0x48, 0x0f, 0x44, 0xc1, 0x48, 0xa9, 1, 0, 0, 0, 0x74, 0x40,
        ]
        && convert.get(106..124)?
            == [
                0x48, 0x8b, 0x7c, 0x24, 0x10, 0x48, 0x8b, 0x44, 0x24, 0x08, 0x48, 0x8b, 0x70, 0x08,
                0x48, 0x8b, 0x50, 0x10,
            ])
    .then_some(())
}
