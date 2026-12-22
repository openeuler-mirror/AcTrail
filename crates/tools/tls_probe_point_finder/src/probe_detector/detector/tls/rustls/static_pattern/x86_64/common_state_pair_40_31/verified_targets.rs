use crate::probe_detector::contract::candidate::verification::VerifiedTarget;

pub(super) fn verified_targets() -> Vec<VerifiedTarget> {
    vec![VerifiedTarget {
        runtime_version: "Rustls 0.23.43 in xiaoO 0.3.0",
        compiler_shape: "x86_64 stripped PIE, 56-byte outbound stack frame",
        identity: None,
        evidence_source: "ELF unwind boundaries, payload copies and CommonState helper calls",
    }]
}
