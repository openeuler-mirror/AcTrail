//! Training and extraction options shared by the trainer, model and monitor.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Granularity {
    Category,
    Kind,
    #[default]
    Tool,
    Command,
}

impl Granularity {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Category => "category",
            Self::Kind => "kind",
            Self::Tool => "tool",
            Self::Command => "command",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "category" => Some(Self::Category),
            "kind" => Some(Self::Kind),
            "tool" => Some(Self::Tool),
            "command" => Some(Self::Command),
            _ => None,
        }
    }
}

/// One step is always one tool-call intent.
pub const TOOL_CALL_UNIT: &str = "tool-call";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelOptions {
    pub granularity: Granularity,
    /// If non-empty, only matching action kinds/symbols/categories are kept.
    pub include_kinds: Vec<String>,
    pub exclude_kinds: Vec<String>,
    pub exclude_categories: Vec<String>,
    /// Step 3 of the paper: drop transitions observed exactly once.
    pub filter_rare: bool,
    /// Drop failed `command.invocation`/`process.exec` PATH-probe noise.
    pub drop_exec_failures: bool,
    pub max_symbol_chars: usize,
    /// Additive smoothing for `P(a | q)`.
    pub alpha: f64,
}

impl Default for ModelOptions {
    fn default() -> Self {
        Self {
            granularity: Granularity::Tool,
            include_kinds: Vec::new(),
            exclude_kinds: Vec::new(),
            exclude_categories: Vec::new(),
            filter_rare: true,
            drop_exec_failures: true,
            max_symbol_chars: 48,
            alpha: 0.01,
        }
    }
}
