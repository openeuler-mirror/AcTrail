use std::ffi::OsString;

use clap::{Command, Error, Parser, error::ErrorKind};

use crate::cli_options::CliOptionFilter;
use crate::cli_selection::CliGroups;
use crate::policy::SelectionDocument;

pub struct CliParser;

impl CliParser {
    /// Parse argv including the executable name. An implicit command must also be public.
    pub fn parse_from<T: Parser>(
        argv: impl IntoIterator<Item = impl Into<OsString> + Clone>,
        default_command: Option<&str>,
    ) -> Result<T, Error> {
        let document = SelectionDocument::bundled()
            .map_err(|message| Error::raw(ErrorKind::InvalidValue, message))?;
        let (mut command, mut groups) = CliGroups::capture(T::command);
        let name = SelectionDocument::program_name(command.get_name())
            .map_err(|message| Error::raw(ErrorKind::InvalidValue, message))?;
        let mut path = vec![name.to_owned()];
        let restrict = document.default.enabled;
        let selection = if restrict { document.cli(name) } else { None };
        let mut options = CliOptionFilter::default();
        groups.expand(&mut command, &mut path, selection, &mut options, &[])?;
        groups.finish(&path)?;
        if restrict && selection.is_none() {
            command = Command::new(name)
                .about("This program has no enabled commands in this build")
                .arg_required_else_help(true);
        } else if let Some(name) = default_command
            && command.find_subcommand(name).is_none()
        {
            if !restrict {
                return Err(Error::raw(
                    ErrorKind::InvalidValue,
                    format!(
                        "unknown default subcommand for {}: {name}",
                        command.get_name()
                    ),
                ));
            }
            command = command
                .subcommand_required(true)
                .arg_required_else_help(true);
        }
        let mut matches = if restrict {
            options.finish_groups(&mut command)?;
            command
                .try_get_matches_from(argv)
                .map_err(CliOptionFilter::public_error)?
        } else {
            command.try_get_matches_from(argv)?
        };
        T::from_arg_matches_mut(&mut matches)
    }
}
