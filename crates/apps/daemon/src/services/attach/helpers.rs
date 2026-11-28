//! Attach-service helpers that do not touch storage or collectors.

use model_core::capability::{Capability, CapabilityRequest, RequestMode};
use provider_evidence::EvidenceBundle;
use provider_label::{ProviderClassifier, ProviderLabelRecord};

pub(super) fn capability_requested(
    requests: &[CapabilityRequest],
    capability: &Capability,
) -> bool {
    requests
        .iter()
        .any(|request| request.mode != RequestMode::Disabled && request.capability == *capability)
}

pub(super) struct NoopProviderClassifier;

impl ProviderClassifier for NoopProviderClassifier {
    fn classify(&self, _evidence: &EvidenceBundle) -> ProviderLabelRecord {
        ProviderLabelRecord::unknown(String::new())
    }
}
