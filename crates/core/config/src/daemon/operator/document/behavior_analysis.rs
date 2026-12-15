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
#[path = "../../../../../../../tests/unit/crates/core/config/daemon/operator/document/behavior_analysis/tests.rs"]
mod tests;
