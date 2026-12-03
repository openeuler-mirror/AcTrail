//! Command-line input parsing for the daemon operator binary.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use config_core::daemon::DEFAULT_OPERATOR_CONFIG_PATH;
use config_export_filter::{CliCommands, CliParser};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AcTraildCommand {
    Run {
        config_path: PathBuf,
    },
    Start {
        config_path: PathBuf,
    },
    Stop {
        config_path: PathBuf,
    },
    Restart {
        config_path: PathBuf,
    },
    Status {
        config_path: PathBuf,
    },
    Plugin {
        config_path: PathBuf,
        command: PluginCommand,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PluginCommand {
    Load {
        manifest_path: PathBuf,
        plugin_config_path: Option<PathBuf>,
        instance_id: String,
        host_grants: Vec<String>,
        persist: bool,
    },
    Unload {
        instance_id: String,
        persist: bool,
    },
    List,
    Status {
        instance_id: String,
    },
    Cmd {
        instance_id: String,
        argv: Vec<String>,
    },
}

pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<AcTraildCommand, String> {
    let argv = std::iter::once(DAEMON_PROGRAM.to_owned()).chain(args);
    let cli = CliParser::parse_from::<AcTraildCli>(argv, None).unwrap_or_else(|error| error.exit());
    cli.command
        .0
        .into_command(cli.config_path.unwrap_or_else(default_config_path))
}

const DAEMON_PROGRAM: &str = "actraild";

#[derive(Clone, Debug, Parser)]
#[command(
    name = DAEMON_PROGRAM,
    about = "Run and supervise the AcTrail daemon",
    version = env!("CARGO_PKG_VERSION")
)]
struct AcTraildCli {
    #[arg(
        long = "config",
        global = true,
        help = "Operator config path",
        value_name = "PATH"
    )]
    config_path: Option<PathBuf>,

    #[command(subcommand)]
    command: CliCommands<AcTraildCommandArgs>,
}

#[derive(Clone, Debug, Subcommand)]
enum AcTraildCommandArgs {
    #[command(about = "Run the daemon in the foreground")]
    Run,
    #[command(about = "Start the daemon in the background")]
    Start,
    #[command(about = "Stop the background daemon")]
    Stop,
    #[command(about = "Restart the background daemon")]
    Restart,
    #[command(about = "Show daemon process state")]
    Status,
    #[command(about = "Manage runtime plugin instances")]
    Plugin(PluginArgs),
}

impl AcTraildCommandArgs {
    fn into_command(self, config_path: PathBuf) -> Result<AcTraildCommand, String> {
        match self {
            Self::Run => Ok(AcTraildCommand::Run { config_path }),
            Self::Start => Ok(AcTraildCommand::Start { config_path }),
            Self::Stop => Ok(AcTraildCommand::Stop { config_path }),
            Self::Restart => Ok(AcTraildCommand::Restart { config_path }),
            Self::Status => Ok(AcTraildCommand::Status { config_path }),
            Self::Plugin(args) => Ok(AcTraildCommand::Plugin {
                config_path,
                command: args.into_command(),
            }),
        }
    }
}

#[derive(Clone, Debug, Args)]
struct PluginArgs {
    #[command(subcommand)]
    command: CliCommands<PluginCommandArgs>,
}

impl PluginArgs {
    fn into_command(self) -> PluginCommand {
        self.command.0.into_command()
    }
}

#[derive(Clone, Debug, Subcommand)]
enum PluginCommandArgs {
    #[command(about = "Load a plugin instance into the running daemon")]
    Load(PluginLoadArgs),
    #[command(about = "Unload a plugin instance from the running daemon")]
    Unload(PluginUnloadArgs),
    #[command(about = "List active plugin instances from the running daemon")]
    List,
    #[command(about = "Show one active plugin instance from the running daemon")]
    Status(PluginInstanceArgs),
    #[command(
        name = "cmd",
        about = "Send a management command to one plugin instance"
    )]
    Cmd(PluginCmdArgs),
}

impl PluginCommandArgs {
    fn into_command(self) -> PluginCommand {
        match self {
            Self::Load(args) => PluginCommand::Load {
                manifest_path: args.manifest_path,
                plugin_config_path: args.plugin_config_path,
                instance_id: args.instance_id,
                host_grants: args.host_grants,
                persist: args.persist,
            },
            Self::Unload(args) => PluginCommand::Unload {
                instance_id: args.instance_id,
                persist: args.persist,
            },
            Self::List => PluginCommand::List,
            Self::Status(args) => PluginCommand::Status {
                instance_id: args.instance_id,
            },
            Self::Cmd(args) => PluginCommand::Cmd {
                instance_id: args.instance_id,
                argv: args.argv,
            },
        }
    }
}

#[derive(Clone, Debug, Args)]
struct PluginLoadArgs {
    #[arg(long = "manifest", value_name = "PATH")]
    manifest_path: PathBuf,

    #[arg(long = "plugin-config", value_name = "PATH")]
    plugin_config_path: Option<PathBuf>,

    #[arg(long = "instance", value_name = "ID")]
    instance_id: String,

    #[arg(long = "grant", value_name = "CAPABILITY[:VALUE]")]
    host_grants: Vec<String>,

    #[arg(long = "persist")]
    persist: bool,
}

#[derive(Clone, Debug, Args)]
struct PluginUnloadArgs {
    #[arg(long = "instance", value_name = "ID")]
    instance_id: String,

    #[arg(long = "persist")]
    persist: bool,
}

#[derive(Clone, Debug, Args)]
struct PluginInstanceArgs {
    #[arg(long = "instance", value_name = "ID")]
    instance_id: String,
}

#[derive(Clone, Debug, Args)]
struct PluginCmdArgs {
    #[arg(long = "instance", value_name = "ID")]
    instance_id: String,

    #[arg(last = true, trailing_var_arg = true, value_name = "PLUGIN_ARG")]
    argv: Vec<String>,
}

fn default_config_path() -> PathBuf {
    PathBuf::from(DEFAULT_OPERATOR_CONFIG_PATH)
}
