//! Build-specific ARM64 profiles for outlined Rustls 0.23.43 functions.

use super::config::verified_build_id;
use super::handshake_locator::HandshakeLocation;
use super::static_pattern::{PatternPairProbeDetector, StaticPatternSpec};
use super::{RUNTIME_BUFFER_PLAINTEXT_SYMBOL, RUNTIME_TAKE_RECEIVED_PLAINTEXT_SYMBOL};
use crate::elf::ElfImage;
use crate::plan::ProbePoint;
use crate::probe_detector::contract::candidate::verification::VerifiedTarget;
use crate::probe_detector::contract::detector::DetectorConfigError;

const BUFFER_0_2_3: &[u8] = &[
    0xff, 0x83, 0x01, 0xd1, 0xfd, 0x7b, 0x05, 0xa9, 0xfd, 0x43, 0x01, 0x91, 0xe0, 0x0b, 0x00, 0xf9,
    0xe1, 0x07, 0x00, 0xf9, 0xe2, 0x0f, 0x00, 0xf9, 0xe8, 0x03, 0x00, 0xaa, 0xe8, 0x13, 0x00, 0xf9,
    0xe2, 0x17, 0x00, 0xf9, 0x13, 0xfa, 0xff, 0x97, 0xe8, 0x07, 0x40, 0xf9, 0xe0, 0x0b, 0x40, 0xf9,
    0xe3, 0x0f, 0x40, 0xf9, 0x00, 0x01, 0xc0, 0x3d, 0xa1, 0x83, 0x00, 0xd1, 0xa0, 0x03, 0x9e, 0x3c,
    0x00, 0x05, 0xc0, 0x3d, 0xa0, 0x03, 0x9f, 0x3c, 0xe8, 0x03, 0x1f, 0x2a, 0x02, 0x01, 0x00, 0x12,
    0xb4, 0xff, 0xff, 0x97,
];
const TAKE_0_2_3: &[u8] = &[
    0xff, 0x03, 0x02, 0xd1, 0xfd, 0x7b, 0x07, 0xa9, 0xfd, 0xc3, 0x01, 0x91, 0xe0, 0x07, 0x00, 0xf9,
    0xe1, 0x0b, 0x00, 0xf9, 0xa0, 0x83, 0x1e, 0xf8, 0xbf, 0x73, 0x1e, 0x38, 0x28, 0x00, 0x80, 0x52,
    0xa8, 0x73, 0x1e, 0x38, 0x00, 0xb0, 0x0c, 0x91, 0xfc, 0x03, 0x00, 0x94, 0x08, 0x00, 0x00, 0x14,
    0xa8, 0x73, 0x5e, 0x38,
];

const BUFFER_0_3_0: &[u8; 72] = &[
    0xff, 0x43, 0x01, 0xd1, 0xfd, 0x7b, 0x04, 0xa9, 0xfd, 0x03, 0x01, 0x91, 0xe0, 0x0b, 0x00, 0xf9,
    0xe1, 0x07, 0x00, 0xf9, 0xe2, 0x0f, 0x00, 0xf9, 0x6b, 0xf9, 0xff, 0x97, 0xe8, 0x07, 0x40, 0xf9,
    0xe0, 0x0b, 0x40, 0xf9, 0xe3, 0x0f, 0x40, 0xf9, 0x00, 0x01, 0xc0, 0x3d, 0xe1, 0x83, 0x00, 0x91,
    0xe0, 0x0b, 0x80, 0x3d, 0x00, 0x05, 0xc0, 0x3d, 0xe0, 0x0f, 0x80, 0x3d, 0xe8, 0x03, 0x1f, 0x2a,
    0x02, 0x01, 0x00, 0x12, 0xbb, 0xff, 0xff, 0x97,
];
const TAKE_0_3_0: &[u8; 48] = &[
    0xff, 0xc3, 0x01, 0xd1, 0xfd, 0x7b, 0x06, 0xa9, 0xfd, 0x83, 0x01, 0x91, 0xe0, 0x07, 0x00, 0xf9,
    0xe1, 0x0b, 0x00, 0xf9, 0xbf, 0xf3, 0x1e, 0x38, 0x28, 0x00, 0x80, 0x52, 0xa8, 0xf3, 0x1e, 0x38,
    0x00, 0xb0, 0x0c, 0x91, 0xc9, 0x04, 0x00, 0x94, 0x08, 0x00, 0x00, 0x14, 0xa8, 0xf3, 0x5e, 0x38,
];

// Each 0.3.0 entry differs by the low byte of one PC-relative BL instruction.
const BUFFER_0_3_0_D42AF52F: &[u8] = &{
    let mut bytes = *BUFFER_0_3_0;
    bytes[24] = 0x88; // 0x1d5db20: bl 0x1d5c140
    bytes
};
const TAKE_0_3_0_D42AF52F: &[u8] = &{
    let mut bytes = *TAKE_0_3_0;
    bytes[36] = 0xac; // 0x1d5c0b4: bl 0x1d5d364
    bytes
};
const HANDSHAKE_0_3_0: &[u32] = &[
    0xd10083ff, 0xa9017bfd, 0x910043fd, 0xf90003e0, 0xf90007e1, 0x52800028, 0x390cd808, 0xf9400028,
    0xf1000108,
];
const HANDSHAKE_CALLER_0_3_0: &[u32] = &[0x52800028, 0x390cdc08, 0x94000252];
const CERTIFICATE_STORE_0_3_0: &[u32] = &[0x3d80bd20, 0xf94413e8, 0xf9018128];

// The certificate chain is stored as three Vec words at CommonState + 0x2f0.
// The Option destructor ignores the -1 capacity niche.
const CERTIFICATE_OFFSET: u64 = 0x2f0;
const CERTIFICATE_OPTION: &[u32] = &[0xf9400008, 0xb1000508, 0x9a9f07e8];

pub(super) struct OutlinedRustlsProfile {
    build_id: &'static str,
    candidate_id: &'static str,
    buffer_pattern_id: &'static str,
    take_pattern_id: &'static str,
    runtime_version: &'static str,
    buffer_entry: u64,
    buffer: &'static [u8],
    take_entry: u64,
    take: &'static [u8],
    handshake_entry: u64,
    handshake: &'static [u32],
    handshake_caller: (u64, &'static [u32]),
    certificate_drop: (u64, &'static [u32]),
    certificate_store: (u64, &'static [u32]),
    certificate_option: u64,
}

impl OutlinedRustlsProfile {
    // The caller sets may_receive at +823, then the outgoing entry sets may_send at +822.
    pub(super) const PROFILES: &[Self] = &[
        Self {
            build_id: "bcf409a1125acd7aad8f2f122b272af8df9f4fbb",
            candidate_id: "aarch64-rustls-common-state-pair-outlined-84-52",
            buffer_pattern_id: "aarch64-rustls-outlined-buffer-plaintext-84",
            take_pattern_id: "aarch64-rustls-outlined-take-received-plaintext-52",
            runtime_version: "Rustls 0.23.43 in xiaoO 0.2.3-1.oe2403sp5",
            buffer_entry: 0x1fdcc48,
            buffer: BUFFER_0_2_3,
            take_entry: 0x1fdb404,
            take: TAKE_0_2_3,
            handshake_entry: 0x1fdb328,
            handshake: &[
                0xd10103ff, 0xa9037bfd, 0x9100c3fd, 0xf90007e0, 0xf9000be1, 0xaa0003e8, 0xf9000fe8,
                0xaa0103e8, 0xf81f03a8, 0x52800028, 0x390cd808, 0xf9400028, 0xf1000108,
            ],
            handshake_caller: (0x1fda910, &[0x52800028, 0x390cdc08, 0x94000284]),
            certificate_drop: (0x1fa2b90, &[0xf94003e8, 0x910bc100, 0x97ffed3e]),
            certificate_store: (0x2034088, &[0x3d80bd20, 0xf94623e8, 0xf9018128]),
            certificate_option: 0x1f9e0a8,
        },
        Self {
            build_id: "147091c32e19f4e50043d1f74c3b704e73c4a212",
            candidate_id: "aarch64-rustls-common-state-pair-outlined-72-48",
            buffer_pattern_id: "aarch64-rustls-outlined-buffer-plaintext-72",
            take_pattern_id: "aarch64-rustls-outlined-take-received-plaintext-48",
            runtime_version: "Rustls 0.23.43 in xiaoO 0.3.0-1.oe2403sp5",
            buffer_entry: 0x1dc4dd0,
            buffer: BUFFER_0_3_0,
            take_entry: 0x1dc32e4,
            take: TAKE_0_3_0,
            handshake_entry: 0x1dc3228,
            handshake: HANDSHAKE_0_3_0,
            handshake_caller: (0x1dc28d8, HANDSHAKE_CALLER_0_3_0),
            certificate_drop: (0x1d77b40, &[0xf94007e8, 0x910bc100, 0x97fff180]),
            certificate_store: (0x1db3cd0, CERTIFICATE_STORE_0_3_0),
            certificate_option: 0x1d74158,
        },
        Self {
            build_id: "d42af52f09979b216cef3ab3d5af775044cbdd8f",
            candidate_id: "aarch64-rustls-common-state-pair-outlined-72-48",
            buffer_pattern_id: "aarch64-rustls-outlined-buffer-plaintext-72",
            take_pattern_id: "aarch64-rustls-outlined-take-received-plaintext-48",
            runtime_version: "Rustls 0.23.43 in xiaoO 0.3.0-1.oe2403sp5",
            buffer_entry: 0x1d5db08,
            buffer: BUFFER_0_3_0_D42AF52F,
            take_entry: 0x1d5c090,
            take: TAKE_0_3_0_D42AF52F,
            handshake_entry: 0x1d5bfd4,
            handshake: HANDSHAKE_0_3_0,
            handshake_caller: (0x1d5b684, HANDSHAKE_CALLER_0_3_0),
            certificate_drop: (0x1d4cbf0, &[0xf94007e8, 0x910bc100, 0x97fff17b]),
            certificate_store: (0x1d98314, CERTIFICATE_STORE_0_3_0),
            certificate_option: 0x1d491f4,
        },
    ];

    pub(super) fn plaintext_pair(&self) -> Result<PatternPairProbeDetector, DetectorConfigError> {
        let identity = verified_build_id(self.build_id)?;
        PatternPairProbeDetector::new(
            self.candidate_id,
            "aarch64",
            [
                StaticPatternSpec {
                    pattern_id: self.buffer_pattern_id,
                    symbol: RUNTIME_BUFFER_PLAINTEXT_SYMBOL,
                    bytes: self.buffer,
                },
                StaticPatternSpec {
                    pattern_id: self.take_pattern_id,
                    symbol: RUNTIME_TAKE_RECEIVED_PLAINTEXT_SYMBOL,
                    bytes: self.take,
                },
            ],
            vec![VerifiedTarget {
                runtime_version: self.runtime_version,
                compiler_shape: "aarch64 build with outlined Rustls functions",
                identity: Some(identity),
                evidence_source: "entry, caller and certificate layout disassembly",
            }],
        )
        .require_verified_identity()
    }

    pub(super) fn connection_layout(
        &self,
        image: &ElfImage,
        points: &[ProbePoint],
    ) -> Option<(HandshakeLocation, u64)> {
        let matches_entry = |symbol: &str, address| {
            points
                .iter()
                .any(|point| point.symbol == symbol && point.virtual_address == address)
        };
        let ranges = image.executable_file_ranges().ok()?;
        let matches_code = |(address, expected): (u64, &[u32])| {
            let Ok(offset) = image.file_offset_for_virtual_address(address) else {
                return false;
            };
            ranges.iter().any(|(start, bytes)| {
                (offset as usize)
                    .checked_sub(*start)
                    .and_then(|index| bytes.get(index..index.checked_add(expected.len() * 4)?))
                    .is_some_and(|bytes| {
                        bytes
                            .chunks_exact(4)
                            .zip(expected)
                            .all(|(bytes, word)| bytes == word.to_le_bytes())
                    })
            })
        };
        (points.len() == 2
            && matches_entry(RUNTIME_BUFFER_PLAINTEXT_SYMBOL, self.buffer_entry)
            && matches_entry(RUNTIME_TAKE_RECEIVED_PLAINTEXT_SYMBOL, self.take_entry)
            && matches_code((self.handshake_entry, self.handshake))
            && matches_code(self.handshake_caller)
            && matches_code(self.certificate_drop)
            && matches_code(self.certificate_store)
            && matches_code((self.certificate_option, CERTIFICATE_OPTION)))
        .then_some((
            HandshakeLocation {
                virtual_address: self.handshake_entry,
                send_field: 822,
                preceding_field: 823,
            },
            CERTIFICATE_OFFSET,
        ))
    }
}
