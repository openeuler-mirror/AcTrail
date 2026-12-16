// Tests for the corresponding production module.
use super::*;

#[test]
fn signature_round_trip() {
    let signature = SourceSignature {
        storage_id: "db".to_string(),
        extractor_version: EXTRACTOR_VERSION,
        config_hash: 1,
        trace_count: 2,
        trace_ids_hash: 3,
        terminal_meta_hash: 4,
    };
    let raw = signature.to_json().unwrap();
    assert_eq!(SourceSignature::from_json(&raw).unwrap(), signature);
}
