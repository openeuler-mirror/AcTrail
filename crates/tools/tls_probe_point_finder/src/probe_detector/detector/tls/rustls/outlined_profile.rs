//! The two outlined Rustls layouts have different stack frames. Resolve
//! every PC-relative call in the target ELF, including the handshake caller.
use super::handshake_locator::HandshakeLocation;
use super::layout::LayoutCode;
use super::static_pattern::{PatternPairProbeDetector, StaticPatternSpec};
use super::{RUNTIME_BUFFER_PLAINTEXT_SYMBOL, RUNTIME_TAKE_RECEIVED_PLAINTEXT_SYMBOL};
use crate::elf::ElfImage;
use crate::plan::ProbePoint;
use crate::probe_detector::contract::candidate::verification::VerifiedTarget;

const CALLER: &[u8] = &[0x28, 0x00, 0x80, 0x52, 0x08, 0xdc, 0x0c, 0x39]; // may_receive = 1
const MAX_LAYOUT_HITS: usize = 64;
const CERTIFICATE_OFFSET: u64 = 0x2f0;
const OPTION_TEST: &[u32] = &[0xf9400008, 0xb1000508, 0x9a9f07e8];

pub(super) struct OutlinedRustlsProfile {
    candidate_id: &'static str,
    buffer_pattern_id: &'static str,
    take_pattern_id: &'static str,
    runtime_version: &'static str,
    buffer: &'static [u8],
    copy_chunks: &'static [u32],
    take: &'static [u8],
    drop_flag_load: u32,
    drop_flag_clear: u32,
    handshake: &'static [u8],
    certificate_drop: &'static [u8],
    certificate_store: &'static [u8],
}

impl OutlinedRustlsProfile {
    pub(super) const STACK_96: Self = Self {
        candidate_id: "aarch64-rustls-common-state-pair-outlined-84-52",
        buffer_pattern_id: "aarch64-rustls-outlined-buffer-plaintext-84",
        take_pattern_id: "aarch64-rustls-outlined-take-received-plaintext-52",
        runtime_version: "Rustls 0.23.43 in xiaoO 0.2.3",
        buffer: &[
            0xff, 0x83, 0x01, 0xd1, 0xfd, 0x7b, 0x05, 0xa9, 0xfd, 0x43, 0x01, 0x91, 0xe0, 0x0b,
            0x00, 0xf9, 0xe1, 0x07, 0x00, 0xf9, 0xe2, 0x0f, 0x00, 0xf9, 0xe8, 0x03, 0x00, 0xaa,
            0xe8, 0x13, 0x00, 0xf9, 0xe2, 0x17, 0x00, 0xf9,
        ],
        copy_chunks: &[
            0xf94007e8, 0xf9400be0, 0xf9400fe3, 0x3dc00100, 0xd10083a1, 0x3c9e03a0, 0x3dc00500,
            0x3c9f03a0, 0x2a1f03e8, 0x12000102,
        ],
        take: &[
            0xff, 0x03, 0x02, 0xd1, 0xfd, 0x7b, 0x07, 0xa9, 0xfd, 0xc3, 0x01, 0x91, 0xe0, 0x07,
            0x00, 0xf9, 0xe1, 0x0b, 0x00, 0xf9, 0xa0, 0x83, 0x1e, 0xf8, 0xbf, 0x73, 0x1e, 0x38,
            0x28, 0x00, 0x80, 0x52, 0xa8, 0x73, 0x1e, 0x38, 0x00, 0xb0, 0x0c, 0x91,
        ],
        drop_flag_load: 0x385e73a8,
        drop_flag_clear: 0x381e73bf,
        handshake: &[
            0xff, 0x03, 0x01, 0xd1, 0xfd, 0x7b, 0x03, 0xa9, 0xfd, 0xc3, 0x00, 0x91, 0xe0, 0x07,
            0x00, 0xf9, 0xe1, 0x0b, 0x00, 0xf9, 0xe8, 0x03, 0x00, 0xaa, 0xe8, 0x0f, 0x00, 0xf9,
            0xe8, 0x03, 0x01, 0xaa, 0xa8, 0x03, 0x1f, 0xf8, 0x28, 0x00, 0x80, 0x52, 0x08, 0xd8,
            0x0c, 0x39, 0x28, 0x00, 0x40, 0xf9, 0x08, 0x01, 0x00, 0xf1,
        ],
        certificate_drop: &[0xe8, 0x03, 0x40, 0xf9, 0x00, 0xc1, 0x0b, 0x91],
        certificate_store: &[
            0x20, 0xbd, 0x80, 0x3d, 0xe8, 0x23, 0x46, 0xf9, 0x28, 0x81, 0x01, 0xf9,
        ],
    };

    pub(super) const STACK_80: Self = Self {
        candidate_id: "aarch64-rustls-common-state-pair-outlined-72-48",
        buffer_pattern_id: "aarch64-rustls-outlined-buffer-plaintext-72",
        take_pattern_id: "aarch64-rustls-outlined-take-received-plaintext-48",
        runtime_version: "Rustls 0.23.43 in xiaoO 0.3.0",
        buffer: &[
            0xff, 0x43, 0x01, 0xd1, 0xfd, 0x7b, 0x04, 0xa9, 0xfd, 0x03, 0x01, 0x91, 0xe0, 0x0b,
            0x00, 0xf9, 0xe1, 0x07, 0x00, 0xf9, 0xe2, 0x0f, 0x00, 0xf9,
        ],
        copy_chunks: &[
            0xf94007e8, 0xf9400be0, 0xf9400fe3, 0x3dc00100, 0x910083e1, 0x3d800be0, 0x3dc00500,
            0x3d800fe0, 0x2a1f03e8, 0x12000102,
        ],
        take: &[
            0xff, 0xc3, 0x01, 0xd1, 0xfd, 0x7b, 0x06, 0xa9, 0xfd, 0x83, 0x01, 0x91, 0xe0, 0x07,
            0x00, 0xf9, 0xe1, 0x0b, 0x00, 0xf9, 0xbf, 0xf3, 0x1e, 0x38, 0x28, 0x00, 0x80, 0x52,
            0xa8, 0xf3, 0x1e, 0x38, 0x00, 0xb0, 0x0c, 0x91,
        ],
        drop_flag_load: 0x385ef3a8,
        drop_flag_clear: 0x381ef3bf,
        handshake: &[
            0xff, 0x83, 0x00, 0xd1, 0xfd, 0x7b, 0x01, 0xa9, 0xfd, 0x43, 0x00, 0x91, 0xe0, 0x03,
            0x00, 0xf9, 0xe1, 0x07, 0x00, 0xf9, 0x28, 0x00, 0x80, 0x52, 0x08, 0xd8, 0x0c, 0x39,
            0x28, 0x00, 0x40, 0xf9, 0x08, 0x01, 0x00, 0xf1,
        ],
        certificate_drop: &[0xe8, 0x07, 0x40, 0xf9, 0x00, 0xc1, 0x0b, 0x91],
        certificate_store: &[
            0x20, 0xbd, 0x80, 0x3d, 0xe8, 0x13, 0x44, 0xf9, 0x28, 0x81, 0x01, 0xf9,
        ],
    };

    pub(super) fn plaintext_pair(&self) -> PatternPairProbeDetector {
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
                identity: None,
                evidence_source: "entry, caller and certificate layout disassembly",
            }],
        )
        .with_layout_check(Self::verify_pair)
    }

    const LAYOUTS: &[Self] = &[Self::STACK_80, Self::STACK_96];

    pub(super) fn register(image: &ElfImage) {
        image.register_pattern_scan(CALLER);
        for layout in Self::LAYOUTS {
            for pattern in [
                layout.handshake,
                layout.certificate_drop,
                layout.certificate_store,
            ] {
                image.register_pattern_scan(pattern);
            }
        }
    }

    fn for_entry(entry: &[u8]) -> Option<&'static Self> {
        Self::LAYOUTS
            .iter()
            .find(|layout| entry.starts_with(layout.buffer))
    }

    pub(super) fn for_points(image: &ElfImage, points: &[ProbePoint]) -> Option<&'static Self> {
        let buffer = points
            .iter()
            .find(|point| point.symbol == RUNTIME_BUFFER_PLAINTEXT_SYMBOL)?;
        Self::for_entry(
            image
                .data()
                .get(usize::try_from(buffer.file_offset).ok()?..)?,
        )
    }

    fn verify_pair(image: &ElfImage, buffer: u64, take: u64) -> Option<()> {
        let code = LayoutCode::new(image)?;
        let outbound = code.function(buffer)?;
        let inbound = code.function(take)?;
        let layout = Self::for_entry(outbound)?;
        if !inbound.starts_with(layout.take) {
            return None;
        }
        let first = layout.buffer.len();
        let flush = code.function(call(buffer, outbound, first)?)?;
        let copy = first + 4;
        // Flush self+0x308 and copy both 16-byte halves of OutboundChunks
        // from the saved x1. The send helper tests may_send at self+822.
        let send = code.function(call(buffer, outbound, copy + layout.copy_chunks.len() * 4)?)?;
        if !matches_words(outbound.get(copy..)?, layout.copy_chunks)
            || !contains_words(flush, &[0x910023e8, 0x910c2000])
            || !contains_words(send, &[0x394cd808, 0x370000e8])
        {
            return None;
        }

        // The reset helper writes 32 at (self+0x32c)+2. Follow the normal
        // branch past the unwind handler to the copy of the 3-word Payload.
        let reset_at = layout.take.len();
        let reset = code.function(call(take, inbound, reset_at)?)?;
        let resume = branch(take, inbound, reset_at + 4, 0x14000000)?;
        let copy = usize::try_from(resume.checked_sub(take)?).ok()?;
        if !contains_words(reset, &[0x52800408, 0x39000808])
            || word(inbound, reset_at + 8)? != layout.drop_flag_load
            || !matches_words(
                inbound.get(copy..)?,
                &[
                    0xf9400be8,
                    0xf94007e9,
                    0x91014129,
                    0xf90003e9,
                    layout.drop_flag_clear,
                    0x3dc00100,
                    0x9100c3e0,
                    0x3d800fe0,
                    0xf9400908,
                    0xf90023e8,
                    0x910063e8,
                ],
            )
        {
            return None;
        }
        // Borrowed payload: the -1 tag selects pointer and length at +8/+16.
        let convert = code.function(call(take, inbound, copy + 44)?)?;
        if !matches_words(convert.get(20..)?, OPTION_TEST)
            || !matches_words(
                convert.get(84..)?,
                &[0xf94003e8, 0xf94007e9, 0xf9400520, 0xf9400921],
            )
            || !matches_words(
                inbound.get(copy + 48..)?,
                &[0x14000001, 0xf94003e0, 0x910063e1],
            )
        {
            return None;
        }
        code.function(call(take, inbound, copy + 60)?)?;
        Some(())
    }

    pub(super) fn connection_layout(
        &self,
        image: &ElfImage,
        points: &[ProbePoint],
    ) -> Option<(HandshakeLocation, u64)> {
        let code = LayoutCode::new(image)?;
        // Symbol discovery can also supply the pair. Check that both
        // functions match this layout before assigning the certificate cookie.
        for (symbol, prefix) in [
            (RUNTIME_BUFFER_PLAINTEXT_SYMBOL, self.buffer),
            (RUNTIME_TAKE_RECEIVED_PLAINTEXT_SYMBOL, self.take),
        ] {
            let point = points.iter().find(|point| point.symbol == symbol)?;
            if !code.function(point.virtual_address)?.starts_with(prefix) {
                return None;
            }
        }
        let ranges = image.executable_file_ranges().ok()?;
        let hits = image.pattern_offsets_for(
            &[
                self.handshake,
                CALLER,
                self.certificate_drop,
                self.certificate_store,
            ],
            &ranges,
        );
        let [handshakes, callers, drops, stores] = hits.as_slice() else {
            return None;
        };
        let [entry] = handshakes.as_slice() else {
            return None;
        };
        let entry = image.virtual_address_for_file_offset(*entry as u64).ok()?;
        let address = |offset: &usize| image.virtual_address_for_file_offset(*offset as u64).ok();
        if points.len() != 2
            || !code.function(entry)?.starts_with(self.handshake)
            || [callers, drops, stores]
                .iter()
                .any(|hits| hits.len() > MAX_LAYOUT_HITS)
        {
            return None;
        }
        let callers = callers
            .iter()
            .filter_map(address)
            .filter(|&pc| code.block(pc, 12).and_then(|body| call(pc, body, 8)) == Some(entry));
        if callers.count() != 1 {
            return None;
        }

        // The destructor and the assignment must call the same Option<Vec>
        // drop helper. Follow the normal successor, excluding unwind copies.
        let mut destructors = drops.iter().filter_map(address).filter_map(|pc| {
            let body = code.block(pc, 24)?;
            if body.get(16..20)? != self.certificate_drop.get(..4)? || word(body, 20)? != 0x91014100
            {
                return None;
            }
            let drop = call(pc, body, 8)?;
            let helper = code.function(drop)?;
            [16, 24]
                .into_iter()
                .any(|at| {
                    helper
                        .get(at..)
                        .is_some_and(|b| matches_words(b, OPTION_TEST))
                })
                .then_some(drop)
        });
        let drop = destructors.next()?;
        if destructors.any(|other| other != drop) {
            return None;
        }
        let assignments = stores
            .iter()
            .filter_map(address)
            .filter(|&store| is_normal_assignment(&code, store, drop));
        if assignments.count() != 1 {
            return None;
        }
        Some((
            HandshakeLocation {
                virtual_address: entry,
                send_field: 822,
                preceding_field: 823,
            },
            CERTIFICATE_OFFSET,
        ))
    }
}

// The normal successor reloads the destination in x9 before storing the
// three Vec words. A copy on the unwind path lacks this incoming branch.
fn is_normal_assignment(code: &LayoutCode<'_>, store: u64, drop: u64) -> bool {
    (24..=128).step_by(4).any(|distance| {
        let Some(pc) = store.checked_sub(distance) else {
            return false;
        };
        // ldr x8,[x8]; add x0,x8,#0x2f0; bl drop; b normal_store
        let Some(body) = code.block(pc, distance as usize + 12) else {
            return false;
        };
        matches_words(body, &[0xf9400108, 0x910bc100])
            && call(pc, body, 8) == Some(drop)
            && branch(pc, body, 12, 0x14000000) == store.checked_sub(12)
            && word(body, distance as usize - 8) == Some(0xf9400109)
    })
}

fn word(body: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        body.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn matches_words(body: &[u8], expected: &[u32]) -> bool {
    expected
        .iter()
        .enumerate()
        .all(|(i, &value)| word(body, i * 4) == Some(value))
}

// Stack setup varies. Only inspect the first 24 instructions of a helper.
fn contains_words(body: &[u8], expected: &[u32]) -> bool {
    (0..96).step_by(4).any(|at| {
        body.get(at..)
            .is_some_and(|tail| matches_words(tail, expected))
    })
}

fn call(entry: u64, body: &[u8], at: usize) -> Option<u64> {
    branch(entry, body, at, 0x94000000)
}

fn branch(entry: u64, body: &[u8], at: usize, opcode: u32) -> Option<u64> {
    let raw = word(body, at)?;
    if !entry.is_multiple_of(4) || raw & 0xfc000000 != opcode {
        return None;
    }
    // Sign-extend imm26, scaled by four relative to the branch itself.
    let displacement = i64::from((raw << 6) as i32 >> 4);
    entry
        .checked_add(at as u64)?
        .checked_add_signed(displacement)
}
