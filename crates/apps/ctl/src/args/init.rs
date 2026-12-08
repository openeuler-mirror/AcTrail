use std::path::PathBuf;

use clap::Args;

use super::{CtlCommand, InitMode};

#[derive(Clone, Debug, Args)]
pub(super) struct InitArgs {
    #[arg(long = "output", value_name = "PATH")]
    output_path: Option<PathBuf>,

    #[arg(
        long = "patch",
        value_name = "PATH",
        help = "Apply a TOML patch; repeat in order, with later values taking precedence"
    )]
    patch_paths: Vec<PathBuf>,

    #[arg(short = 'f', long = "force")]
    force: bool,

    #[arg(
        long,
        value_enum,
        ignore_case = true,
        help = "Configuration preset: C/complete (default) or P/profile; --patch overrides it"
    )]
    mode: Option<InitMode>,
}

impl InitArgs {
    pub(super) fn into_command(
        self,
        config_path: PathBuf,
        explicit_config: bool,
    ) -> Result<CtlCommand, String> {
        if explicit_config && self.output_path.is_some() {
            return Err("init accepts either --output or --config, not both".to_string());
        }
        Ok(CtlCommand::Init {
            config_path: self.output_path.unwrap_or(config_path),
            force: self.force,
            patch_paths: self.patch_paths,
            mode: self.mode,
        })
    }
}
