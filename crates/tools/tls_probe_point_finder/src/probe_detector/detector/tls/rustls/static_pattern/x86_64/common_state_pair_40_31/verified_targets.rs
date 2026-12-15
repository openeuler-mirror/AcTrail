use crate::probe_detector::contract::candidate::verification::VerifiedTarget;
use crate::probe_detector::contract::detector::DetectorConfigError;
use crate::probe_detector::detector::tls::rustls::config::verified_build_id;

const BUILD_IDS: &[&str] = &[
    "fb0bea668054b337d223d7de2a77ff57ab67b665",
    "691033ae0a8c6d4498ec936ee2f943aef3c615b9",
];

pub(super) fn verified_targets() -> Result<Vec<VerifiedTarget>, DetectorConfigError> {
    BUILD_IDS
        .iter()
        .map(|build_id| {
            Ok(VerifiedTarget {
                runtime_version: "Rustls 0.23.43 in xiaoO 0.3.0-1.oe2403sp5",
                compiler_shape: "x86_64 stripped PIE, 56-byte outbound stack frame",
                identity: Some(verified_build_id(build_id)?),
                evidence_source: "ELF unwind ranges, Rustls source and verified function bodies",
            })
        })
        .collect()
}
