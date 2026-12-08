//! Operator serialization of the optional behavior analysis configuration.

use std::path::PathBuf;

use fsm_monitor::{Granularity, TOOL_CALL_UNIT};
use serde::{Deserialize, Serialize};

use crate::daemon::{FsmConfig, FsmRebuildPolicy};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct BehaviorAnalysisDocument {
    enabled: bool,
    db_path: String,
    granularity: String,
    /// Removed option, accepted only for configs written before the step unit
    /// was fixed to `tool-call`.
    #[serde(default, skip_serializing)]
    unit: Option<String>,
    include_kinds: Vec<String>,
    exclude_kinds: Vec<String>,
    exclude_categories: Vec<String>,
    filter_rare: bool,
    drop_exec_failures: bool,
    max_symbol_chars: usize,
    trace_names: Vec<String>,
    include_active_traces: bool,
    metrics_sample_traces: usize,
    progress_update_every: usize,
    rebuild_policy: String,
}

impl Default for BehaviorAnalysisDocument {
    fn default() -> Self {
        Self::from_config(&FsmConfig::default())
    }
}

impl BehaviorAnalysisDocument {
    pub(super) fn from_config(config: &FsmConfig) -> Self {
        Self {
            enabled: config.enabled,
            db_path: config.db_path.display().to_string(),
            granularity: config.granularity.as_str().to_string(),
            unit: None,
            include_kinds: config.include_kinds.clone(),
            exclude_kinds: config.exclude_kinds.clone(),
            exclude_categories: config.exclude_categories.clone(),
            filter_rare: config.filter_rare,
            drop_exec_failures: config.drop_exec_failures,
            max_symbol_chars: config.max_symbol_chars,
            trace_names: config.trace_names.clone(),
            include_active_traces: config.include_active_traces,
            metrics_sample_traces: config.metrics_sample_traces,
            progress_update_every: config.progress_update_every,
            rebuild_policy: config.rebuild_policy.as_str().to_string(),
        }
    }

    pub(super) fn to_config(&self) -> Result<FsmConfig, String> {
        let granularity = Granularity::parse(&self.granularity)
            .ok_or_else(|| format!("unknown behavior_analysis.granularity {}", self.granularity))?;
        if let Some(unit) = &self.unit
            && unit != TOOL_CALL_UNIT
        {
            return Err(format!(
                "behavior_analysis.unit is fixed to {TOOL_CALL_UNIT}; remove unit = {unit:?}"
            ));
        }
        let rebuild_policy = FsmRebuildPolicy::parse(&self.rebuild_policy).ok_or_else(|| {
            format!(
                "unknown behavior_analysis.rebuild_policy {}",
                self.rebuild_policy
            )
        })?;
        let config = FsmConfig {
            enabled: self.enabled,
            db_path: PathBuf::from(self.db_path.trim()),
            granularity,
            include_kinds: self.include_kinds.clone(),
            exclude_kinds: self.exclude_kinds.clone(),
            exclude_categories: self.exclude_categories.clone(),
            filter_rare: self.filter_rare,
            drop_exec_failures: self.drop_exec_failures,
            max_symbol_chars: self.max_symbol_chars,
            trace_names: self.trace_names.clone(),
            include_active_traces: self.include_active_traces,
            metrics_sample_traces: self.metrics_sample_traces,
            progress_update_every: self.progress_update_every,
            rebuild_policy,
        };
        config.validate()?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_round_trips() {
        let document = BehaviorAnalysisDocument::default();
        let config = document.to_config().unwrap();
        assert_eq!(config, FsmConfig::default());
        assert_eq!(BehaviorAnalysisDocument::from_config(&config), document);
    }

    #[test]
    fn parses_overrides() {
        let document: BehaviorAnalysisDocument = toml::from_str(
            r#"
enabled = true
db_path = "/tmp/fsm.sqlite"
granularity = "kind"
unit = "tool-call"
filter_rare = false
rebuild_policy = "always"
trace_names = ["SWE-opencode"]
"#,
        )
        .unwrap();
        let config = document.to_config().unwrap();
        assert!(config.enabled);
        assert_eq!(config.granularity, Granularity::Kind);
        assert!(!config.filter_rare);
        assert_eq!(config.rebuild_policy, FsmRebuildPolicy::Always);
        assert_eq!(config.trace_names, vec!["SWE-opencode".to_string()]);
    }

    #[test]
    fn legacy_unit_is_accepted_only_as_tool_call() {
        let accepted: BehaviorAnalysisDocument = toml::from_str(r#"unit = "tool-call""#).unwrap();
        assert!(accepted.to_config().is_ok());

        let rejected: BehaviorAnalysisDocument = toml::from_str(r#"unit = "action""#).unwrap();
        assert!(rejected.to_config().is_err());
    }

    #[test]
    fn generated_config_omits_the_removed_unit() {
        let raw = toml::to_string(&BehaviorAnalysisDocument::default()).unwrap();
        assert!(!raw.contains("unit"));
    }
}
