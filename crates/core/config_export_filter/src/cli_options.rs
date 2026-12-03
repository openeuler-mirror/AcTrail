use std::borrow::Cow;
use std::mem;
use std::sync::OnceLock;

use clap::builder::Resettable;
use clap::error::{ContextKind, ErrorKind};
use clap::{Arg, Command, Error, Id};

use crate::policy::CliSelection;

#[derive(Default)]
pub(super) struct CliOptionFilter {
    hidden_count: usize,
    groups: Vec<GroupCheck>,
}

struct GroupCheck {
    path: Vec<String>,
    hidden: Vec<Id>,
}

impl CliOptionFilter {
    pub(super) fn select_options<'a>(
        &mut self,
        selection: &CliSelection,
        command: &mut Command,
        path: &[String],
        inherited: &'a [Id],
    ) -> Result<Cow<'a, [Id]>, Error> {
        let invalid = |reason: String| {
            Error::raw(
                ErrorKind::InvalidValue,
                format!("invalid whitelist.toml for {}: {reason}", path.join(" ")),
            )
        };
        let auto_version = !command.is_disable_version_flag_set()
            && (command.get_version().is_some() || command.get_long_version().is_some());
        for (index, option) in selection.options.iter().enumerate() {
            if selection.options[..index].contains(option) {
                return Err(invalid(format!("duplicate option {option}")));
            }
            if !(auto_version && option == "--version")
                && !command.get_arguments().any(|arg| Self::named(arg, option))
            {
                return Err(invalid(format!("unknown local option {option}")));
            }
        }
        let mut hidden = Vec::new();
        let mut globals = Cow::Borrowed(inherited);
        for arg in command.get_arguments() {
            // clap propagates a global only through commands that do not redeclare its ID.
            if let Some(index) = globals.iter().position(|parent| parent == arg.get_id()) {
                globals.to_mut().remove(index);
            }
            if arg.is_positional() || selection.options.iter().any(|name| Self::named(arg, name)) {
                continue;
            }
            if arg.is_required_set() {
                let spelling = match arg.get_long() {
                    Some(name) => format!("--{name}"),
                    None => format!("-{}", arg.get_short().expect("named argument")),
                };
                return Err(invalid(format!("missing required option {spelling}")));
            }
            if arg.is_global_set() {
                globals.to_mut().push(arg.get_id().clone());
            }
            hidden.push(arg.get_id().clone());
        }
        for id in &hidden {
            let long = self.hidden_long();
            *command = mem::take(command).mut_arg(id, |arg| {
                arg.hide(true)
                    .long(long)
                    .short(None)
                    .alias(None)
                    .short_alias(None)
            });
        }
        if auto_version && !selection.options.iter().any(|name| name == "--version") {
            *command = mem::take(command)
                .disable_version_flag(true)
                .propagate_version(false);
        }
        hidden.extend(
            inherited
                .iter()
                .filter(|id| !command.get_arguments().any(|a| a.get_id() == *id))
                .cloned(),
        );
        // An empty declaration can receive members from Arg::group when clap builds it.
        if !hidden.is_empty()
            || command
                .get_groups()
                .any(|g| g.is_required_set() && g.get_args().next().is_none())
        {
            self.groups.push(GroupCheck {
                path: path.to_owned(),
                hidden,
            });
        }
        Ok(globals)
    }

    pub(super) fn finish_groups(&mut self, root: &mut Command) -> Result<(), Error> {
        if self.groups.is_empty() {
            return Ok(());
        }
        // Work on the same tree clap will parse, after it has inherited globals and merged
        // both ArgGroup::args and Arg::group. These memberships are only built once.
        root.build();
        for check in self.groups.drain(..) {
            let mut command = &mut *root;
            for name in &check.path[1..] {
                command = command.find_subcommand_mut(name).expect("selected command");
            }
            let mut changes = Vec::new();
            for group in command.get_groups() {
                if group.is_required_set() && group.get_args().all(|id| check.hidden.contains(id)) {
                    return Err(Error::raw(
                        ErrorKind::InvalidValue,
                        format!(
                            "invalid whitelist.toml for {}: no public argument for required group {}",
                            check.path.join(" "),
                            group.get_id()
                        ),
                    ));
                }
                if group.get_args().any(|id| check.hidden.contains(id)) {
                    let members: Vec<_> = group
                        .get_args()
                        .filter(|id| !check.hidden.contains(id))
                        .cloned()
                        .collect();
                    changes.push((group.get_id().clone(), members));
                }
            }
            for (id, members) in changes {
                *command =
                    mem::take(command).mut_group(id, |g| g.arg(Resettable::Reset).args(members));
            }
        }
        Ok(())
    }

    fn named(arg: &Arg, name: &str) -> bool {
        if let Some(long) = arg.get_long() {
            name.strip_prefix("--") == Some(long)
        } else {
            arg.get_short().is_some_and(|short| {
                name.strip_prefix('-').and_then(|s| s.strip_prefix(short)) == Some("")
            })
        }
    }

    fn hidden_long(&mut self) -> &'static str {
        // Keep the native ID and typed defaults. clap splits at the first '=' so these
        // distinct keys cannot match or resemble any long spelling presented to the parser.
        // Each block supplies static slices for every parse, including inherited globals.
        static BLOCKS: [OnceLock<String>; usize::BITS as usize] =
            [const { OnceLock::new() }; usize::BITS as usize];
        self.hidden_count += 1;
        let width = self.hidden_count.next_power_of_two();
        let block = BLOCKS[width.trailing_zeros() as usize].get_or_init(|| "=".repeat(width));
        &block[..self.hidden_count]
    }

    pub(super) fn public_error(error: Error) -> Error {
        if matches!(
            error.kind(),
            ErrorKind::MissingRequiredArgument | ErrorKind::ArgumentConflict
        ) && [
            ContextKind::InvalidArg,
            ContextKind::PriorArg,
            ContextKind::Usage,
        ]
        .iter()
        .any(|context| {
            error
                .get(*context)
                .is_some_and(|value| value.to_string().contains("--="))
        }) {
            return Error::raw(
                error.kind(),
                "this combination of arguments requires an unavailable option",
            );
        }
        error
    }
}
