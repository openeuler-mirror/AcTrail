//! Source fingerprint used to decide whether a stored model is up to date.
//!
//! The daemon computes a signature by scanning trace metadata only (no
//! semantic actions). A stored model is reused when the signature matches;
//! otherwise the model is rebuilt.

use serde::{Deserialize, Serialize};

/// Bump when the activity extraction rules (`phi`) change in a way that makes
/// previously trained models incompatible.
pub const EXTRACTOR_VERSION: u16 = 2;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SourceSignature {
    /// Storage identity (database path or backend name).
    pub storage_id: String,
    pub extractor_version: u16,
    /// Hash of the model-affecting configuration.
    pub config_hash: u64,
    /// Number of traces in the corpus. Primary rebuild trigger.
    pub trace_count: u64,
    /// Hash of the sorted trace ids; catches delete+add with the same count.
    pub trace_ids_hash: u64,
    /// Hash of terminal lifecycle metadata; catches late finalization.
    pub terminal_meta_hash: u64,
}

impl SourceSignature {
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn from_json(raw: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(raw)
    }
}

/// FNV-1a over bytes. Stable for the lifetime of the stored signature.
pub fn fnv1a_bytes(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

pub fn fnv1a_u64(value: u64) -> u64 {
    fnv1a_bytes(&value.to_le_bytes())
}

pub fn combine_hash(current: u64, value: u64) -> u64 {
    current ^ fnv1a_u64(value)
}

#[cfg(test)]
mod tests {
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
}
