use crate::elf::ElfImage;
use crate::probe_detector::contract::detection::{
    DetectionError, DetectionEvidence, DetectionOutcome, ProbeContext,
};
use crate::probe_detector::contract::detector::{
    DetectorConfigError, ProbeDetector, ProbeDetectorConfig,
};
use crate::probe_detector::contract::identity::{DetectorId, DetectorPath};
use crate::probe_detector::contract::selection::DetectionSelector;

use super::Aarch64RustlsProbeDetectorConfig;
use super::common_state_pair_48_56::CommonStatePair4856ProbeDetector;
use super::common_state_pair_52_64::CommonStatePair5264ProbeDetector;
use super::common_state_pair_52_64_stack160::CommonStatePair5264Stack160ProbeDetector;
use super::common_state_pair_52_64_x22::CommonStatePair5264X22ProbeDetector;
use crate::probe_detector::detector::tls::rustls::outlined_profile::OutlinedRustlsProfile;
use crate::probe_detector::detector::tls::rustls::static_pattern::PatternPairProbeDetector;

struct OutlinedCandidate {
    profile: &'static OutlinedRustlsProfile,
    pair: PatternPairProbeDetector,
}

pub(crate) struct Aarch64RustlsProbeDetector {
    path: DetectorPath,
    match_limit: usize,
    selector: DetectionSelector,
    candidates: [PatternPairProbeDetector; 4],
    outlined: Vec<OutlinedCandidate>,
}

impl Aarch64RustlsProbeDetector {
    pub(crate) fn try_new(
        config: Aarch64RustlsProbeDetectorConfig,
    ) -> Result<Self, DetectorConfigError> {
        config.validate()?;
        let mut outlined = Vec::with_capacity(OutlinedRustlsProfile::PROFILES.len());
        for profile in OutlinedRustlsProfile::PROFILES {
            outlined.push(OutlinedCandidate {
                profile,
                pair: profile.plaintext_pair()?,
            });
        }
        Ok(Self {
            outlined,
            path: DetectorPath::root(DetectorId::new("tls"))
                .child(DetectorId::new("rustls"))
                .child(DetectorId::new("static-pattern"))
                .child(DetectorId::new("aarch64")),
            match_limit: config.match_limit,
            selector: DetectionSelector::new(config.selection),
            candidates: [
                CommonStatePair5264ProbeDetector::try_new(config.common_state_pair_52_64)?
                    .into_pattern_pair(),
                CommonStatePair4856ProbeDetector::try_new(config.common_state_pair_48_56)?
                    .into_pattern_pair(),
                CommonStatePair5264X22ProbeDetector::try_new(config.common_state_pair_52_64_x22)?
                    .into_pattern_pair(),
                CommonStatePair5264Stack160ProbeDetector::try_new(
                    config.common_state_pair_52_64_stack160,
                )?
                .into_pattern_pair(),
            ],
        })
    }

    fn outlined_candidate(&self, image: &ElfImage) -> Option<&OutlinedCandidate> {
        if image.arch().as_str() != "aarch64" {
            return None;
        }
        self.outlined
            .iter()
            .find(|candidate| candidate.pair.accepts_identity(image.identity()))
    }

    pub(in crate::probe_detector::detector::tls::rustls::static_pattern) fn outlined_profile(
        &self,
        image: &ElfImage,
    ) -> Option<&'static OutlinedRustlsProfile> {
        self.outlined_candidate(image)
            .map(|candidate| candidate.profile)
    }

    pub(crate) fn register_executable_patterns(&self, image: &ElfImage) {
        if image.arch().as_str() != "aarch64" {
            return;
        }
        if let Some(candidate) = self.outlined_candidate(image) {
            candidate.pair.register_executable_patterns(image);
            return;
        }
        for candidate in &self.candidates {
            candidate.register_executable_patterns(image);
        }
    }
}

impl ProbeDetector for Aarch64RustlsProbeDetector {
    fn path(&self) -> &DetectorPath {
        &self.path
    }

    fn detect(&self, context: &ProbeContext<'_>) -> Result<DetectionOutcome, DetectionError> {
        if context.probe.image.arch().as_str() != "aarch64" {
            return Ok(DetectionOutcome::Inapplicable(
                DetectionEvidence::new(self.path.clone(), context.target.architecture.clone())
                    .rejected("aarch64 Rustls detector received another architecture"),
            ));
        }
        if let Some(candidate) = self.outlined_candidate(context.probe.image) {
            return Ok(candidate.pair.detect_outcome(context, self.match_limit));
        }
        let mut outcomes = Vec::with_capacity(self.candidates.len());
        for candidate in &self.candidates {
            outcomes.push(candidate.detect_outcome(context, self.match_limit));
        }
        Ok(self.selector.select(
            DetectionEvidence::new(self.path.clone(), context.target.architecture.clone()),
            outcomes,
        ))
    }
}
