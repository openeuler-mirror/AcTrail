//! `actrailviewer fsm` argument model.

use std::path::PathBuf;

use clap::{Args, Subcommand};
use config_export_filter::CliCommands;

use crate::command::OutputFormat;

pub const DEFAULT_FSM_DB: &str = "/var/lib/actrail/analysis/fsm.sqlite";

#[derive(Clone, Debug, Args)]
pub struct FsmCommandArgs {
    #[arg(
        long = "fsm-db",
        global = true,
        value_name = "PATH",
        default_value = DEFAULT_FSM_DB
    )]
    pub fsm_db: PathBuf,

    #[command(subcommand)]
    pub command: CliCommands<FsmCommand>,
}

#[derive(Clone, Debug, Subcommand)]
pub enum FsmCommand {
    #[command(about = "Train an FSM from stored traces")]
    Train(TrainArgs),
    #[command(about = "Show the active FSM model")]
    Show(ShowArgs),
    #[command(about = "Predict the next activity after a prefix")]
    Predict(PredictArgs),
    #[command(about = "Replay one trace through the runtime monitor")]
    Monitor(MonitorArgs),
    #[command(about = "Report per-trace behavioural signals")]
    Report(ReportArgs),
}

#[derive(Clone, Debug, Args)]
pub struct TrainArgs {
    #[arg(long, default_value = "tool", value_parser = ["category", "kind", "tool", "command"])]
    pub granularity: String,

    #[arg(long = "include-kind", value_name = "PATTERN")]
    pub include_kinds: Vec<String>,

    #[arg(long = "exclude-kind", value_name = "PATTERN")]
    pub exclude_kinds: Vec<String>,

    #[arg(long = "exclude-category", value_name = "PATTERN")]
    pub exclude_categories: Vec<String>,

    #[arg(long = "no-filter-rare")]
    pub no_filter_rare: bool,

    #[arg(long = "keep-exec-failures")]
    pub keep_exec_failures: bool,

    #[arg(long = "max-symbol-chars", default_value_t = 48)]
    pub max_symbol_chars: usize,

    #[arg(long = "trace-name", value_name = "NAME")]
    pub trace_names: Vec<String>,

    #[arg(long = "trace-id", value_name = "ID")]
    pub trace_ids: Vec<u64>,
}

#[derive(Clone, Debug, Args)]
pub struct ShowArgs {}

#[derive(Clone, Debug, Args)]
pub struct PredictArgs {
    /// Comma-separated symbol prefix, for example `tool:bash,tool:read`.
    #[arg(long, value_name = "SYMBOLS")]
    pub prefix: String,

    #[arg(long = "top-k", default_value_t = 5)]
    pub top_k: usize,
}

#[derive(Clone, Debug, Args)]
pub struct MonitorArgs {
    #[arg(long = "trace-id", value_name = "ID")]
    pub trace_id: u64,
}

#[derive(Clone, Debug, Args)]
pub struct ReportArgs {
    #[arg(long = "trace-name", value_name = "NAME")]
    pub trace_names: Vec<String>,

    #[arg(long = "trace-id", value_name = "ID")]
    pub trace_ids: Vec<u64>,

    #[arg(long, value_name = "N")]
    pub limit: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct FsmInvocation {
    pub command: FsmCommand,
    pub fsm_db: PathBuf,
    pub config_path: PathBuf,
    pub storage_path: Option<PathBuf>,
    pub storage_config_path: Option<PathBuf>,
    pub output_format: OutputFormat,
}

impl FsmCommand {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Train(_) => "train",
            Self::Show(_) => "show",
            Self::Predict(_) => "predict",
            Self::Monitor(_) => "monitor",
            Self::Report(_) => "report",
        }
    }
}
