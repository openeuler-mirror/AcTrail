//! Command-line input for actrailweb.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use clap::{Args, Parser, Subcommand};
use config_core::daemon::{DEFAULT_OPERATOR_CONFIG_PATH, OperatorConfig, WebAlertsConfig};
use config_export_filter::{CliCommands, CliParser};
use storage_contracts::StorageConfig;

#[derive(Clone, Debug, PartialEq)]
pub struct FsmWebConfig {
    pub enabled: bool,
    pub db_path: PathBuf,
    pub control_socket: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WebConfig {
    pub storage: StorageConfig,
    pub cluster_root: Option<PathBuf>,
    pub listen_addr: SocketAddr,
    pub request_read_timeout: Option<Duration>,
    pub alerts: WebAlertsConfig,
    pub operator_config_path: Option<PathBuf>,
    pub operator_config: Option<OperatorConfig>,
    pub(crate) operator_config_text: Option<Arc<str>>,
    pub fsm: Option<FsmWebConfig>,
}

#[derive(Parser)]
#[command(
    name = "actrailweb",
    about = "Read AcTrail traces and manage local configuration through the web UI",
    args_conflicts_with_subcommands = true
)]
struct WebCli {
    #[command(flatten)]
    flags: WebFlags,
    #[command(subcommand)]
    command: Option<CliCommands<WebCommand>>,
}

#[derive(Subcommand)]
enum WebCommand {
    /// Read traces from the cluster center.
    Cluster {
        #[command(flatten)]
        flags: WebFlags,
        /// Cluster center root directory. Defaults to cluster.center.root_dir.
        #[arg(long, value_name = "PATH", allow_hyphen_values = true)]
        cluster_root: Option<PathBuf>,
    },
}

#[derive(Args)]
struct WebFlags {
    /// Operator config path. Defaults to /etc/actrail/actraild.conf.
    #[arg(long, value_name = "PATH", allow_hyphen_values = true)]
    config: Option<PathBuf>,
    /// Override the storage path.
    #[arg(long, value_name = "PATH", allow_hyphen_values = true)]
    storage_path: Option<String>,
    /// FSM model database when no operator config is used.
    #[arg(long, value_name = "PATH", allow_hyphen_values = true)]
    fsm_db: Option<String>,
    /// Override the listening address.
    #[arg(long, value_name = "ADDR")]
    addr: Option<IpAddr>,
    /// Override the listening port.
    #[arg(long, value_name = "PORT")]
    port: Option<u16>,
    /// Request read timeout in milliseconds, or disabled.
    #[arg(long, value_name = "MILLIS|disabled")]
    request_read_timeout_ms: Option<String>,
}

#[derive(Debug)]
pub enum WebArgsError {
    Arguments(clap::Error),
    Configuration(String),
}

impl std::fmt::Display for WebArgsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Arguments(error) => write!(formatter, "{error}"),
            Self::Configuration(error) => {
                write!(formatter, "load Web configuration failed: {error}")
            }
        }
    }
}

impl std::error::Error for WebArgsError {}

pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<WebConfig, WebArgsError> {
    let mut args = args.into_iter().collect::<Vec<_>>();
    // Keep the standalone help command available even when every business subcommand is filtered.
    if args == ["help"] {
        args[0] = "--help".into();
    }
    let argv = std::iter::once("actrailweb".to_owned()).chain(args);
    let root = CliParser::parse_from::<WebCli>(argv, None).map_err(WebArgsError::Arguments)?;
    let config = match root.command.map(|command| command.0) {
        Some(WebCommand::Cluster {
            flags,
            cluster_root,
        }) => flags.resolve().and_then(|mut config| {
            let root = cluster_root
                .or_else(|| {
                    config
                        .operator_config
                        .as_ref()
                        .map(|operator| operator.cluster.center.root_dir.clone())
                })
                .ok_or("missing required flag --cluster-root")?;
            if root.as_os_str().is_empty() {
                return Err("--cluster-root must not be empty".into());
            }
            config.cluster_root = Some(root);
            Ok(config)
        }),
        None => root.flags.resolve(),
    };
    config.map_err(WebArgsError::Configuration)
}

impl WebFlags {
    fn resolve(self) -> Result<WebConfig, String> {
        let path = self.config.or_else(|| {
            self.storage_path
                .is_none()
                .then(|| PathBuf::from(DEFAULT_OPERATOR_CONFIG_PATH))
        });
        let text = path
            .as_ref()
            .map(|path| {
                file_permissions::FilePermissions
                    .read_only(path)
                    .map_err(|error| format!("read config {}: {error}", path.display()))
            })
            .transpose()?;
        let mut operator_config = text.as_deref().map(OperatorConfig::parse).transpose()?;
        let config = operator_config.as_ref();
        let storage = match self.storage_path {
            Some(value) if value.is_empty() => {
                return Err("--storage-path must not be empty".to_owned());
            }
            Some(value) => StorageConfig::sqlite_path(value),
            None => config
                .ok_or("missing required flag --storage-path")?
                .storage
                .clone(),
        };
        let configured_addr = config.map(|config| config.web.listen_addr);
        let addr = self
            .addr
            .or_else(|| configured_addr.map(|addr| addr.ip()))
            .ok_or("missing required flag --addr")?;
        let port = self
            .port
            .or_else(|| configured_addr.map(|addr| addr.port()))
            .ok_or("missing required flag --port")?;
        let listen_addr = SocketAddr::new(addr, port);
        let request_read_timeout = match self.request_read_timeout_ms.as_deref() {
            Some("disabled") => None,
            Some(raw) => {
                let millis: std::num::NonZeroU64 = raw
                    .parse()
                    .map_err(|error| format!("invalid --request-read-timeout-ms: {error}"))?;
                Some(Duration::from_millis(millis.get()))
            }
            None => {
                config
                    .ok_or("missing required flag --request-read-timeout-ms")?
                    .web
                    .request_read_timeout
            }
        };
        let alerts = config.map(|config| config.web.alerts).unwrap_or_default();
        let fsm = if let Some(path) = self.fsm_db {
            if path.is_empty() {
                return Err("--fsm-db must not be empty".to_owned());
            }
            Some(FsmWebConfig {
                enabled: true,
                db_path: PathBuf::from(path),
                control_socket: None,
            })
        } else {
            config.map(|config| FsmWebConfig {
                enabled: config.fsm.enabled,
                db_path: config.fsm.db_path.clone(),
                control_socket: Some(config.socket_path.clone()),
            })
        };
        if let Some(operator) = &mut operator_config {
            operator.storage = storage.clone();
            operator.web.listen_addr = listen_addr;
            operator.web.request_read_timeout = request_read_timeout;
        }
        Ok(WebConfig {
            storage,
            cluster_root: None,
            listen_addr,
            request_read_timeout,
            alerts,
            operator_config_path: path,
            operator_config,
            operator_config_text: text.map(Into::into),
            fsm,
        })
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/crates/apps/web/args/tests.rs"]
mod tests;
