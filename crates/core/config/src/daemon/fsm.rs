//! FSM analysis configuration.

use std::path::PathBuf;

use fsm_monitor::{Granularity, ModelOptions};

pub const DEFAULT_FSM_DB_PATH: &str = "/var/lib/actrail/analysis/fsm.sqlite";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FsmRebuildPolicy {
    #[default]
    OnChange,
    Always,
}

impl FsmRebuildPolicy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OnChange => "on-change",
            Self::Always => "always",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "on-change" => Some(Self::OnChange),
            "always" => Some(Self::Always),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FsmConfig {
    pub enabled: bool,
    pub db_path: PathBuf,
    pub granularity: Granularity,
    pub include_kinds: Vec<String>,
    pub exclude_kinds: Vec<String>,
    pub exclude_categories: Vec<String>,
    pub filter_rare: bool,
    pub drop_exec_failures: bool,
    pub max_symbol_chars: usize,
    pub trace_names: Vec<String>,
    pub include_active_traces: bool,
    pub metrics_sample_traces: usize,
    pub progress_update_every: usize,
    pub rebuild_policy: FsmRebuildPolicy,
}

impl Default for FsmConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            db_path: PathBuf::from(DEFAULT_FSM_DB_PATH),
            granularity: Granularity::Tool,
            include_kinds: Vec::new(),
            exclude_kinds: Vec::new(),
            exclude_categories: Vec::new(),
            filter_rare: true,
            drop_exec_failures: true,
            max_symbol_chars: 48,
            trace_names: Vec::new(),
            include_active_traces: false,
            metrics_sample_traces: 0,
            progress_update_every: 10,
            rebuild_policy: FsmRebuildPolicy::OnChange,
        }
    }
}

impl FsmConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.db_path.as_os_str().is_empty() {
            return Err("fsm.db_path must not be empty".to_string());
        }
        if self.max_symbol_chars == 0 {
            return Err("fsm.max_symbol_chars must be greater than zero".to_string());
        }
        if self.progress_update_every == 0 {
            return Err("fsm.progress_update_every must be greater than zero".to_string());
        }
        Ok(())
    }

    pub fn model_options(&self) -> ModelOptions {
        ModelOptions {
            granularity: self.granularity,
            include_kinds: self.include_kinds.clone(),
            exclude_kinds: self.exclude_kinds.clone(),
            exclude_categories: self.exclude_categories.clone(),
            filter_rare: self.filter_rare,
            drop_exec_failures: self.drop_exec_failures,
            max_symbol_chars: self.max_symbol_chars,
            ..ModelOptions::default()
        }
    }
}
