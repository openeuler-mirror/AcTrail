use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::mem;

use clap::{ArgMatches, Command, Error, FromArgMatches, Id, Subcommand, error::ErrorKind};

use crate::cli_options::CliOptionFilter;
use crate::policy::CliSelection;

/// Mark a subcommand group for selection by `CliParser`.
///
/// Put group-wide clap settings on the enclosing `Parser` or `Args` type. Restricted
/// builds transfer the selected subcommands from `T` and keep the enclosing type's settings.
#[derive(Clone, Debug)]
pub struct CliCommands<T>(pub T);

impl<T: FromArgMatches> FromArgMatches for CliCommands<T> {
    fn from_arg_matches(matches: &ArgMatches) -> Result<Self, Error> {
        T::from_arg_matches(matches).map(Self)
    }

    fn from_arg_matches_mut(matches: &mut ArgMatches) -> Result<Self, Error> {
        T::from_arg_matches_mut(matches).map(Self)
    }

    fn update_from_arg_matches(&mut self, matches: &ArgMatches) -> Result<(), Error> {
        self.0.update_from_arg_matches(matches)
    }

    fn update_from_arg_matches_mut(&mut self, matches: &mut ArgMatches) -> Result<(), Error> {
        self.0.update_from_arg_matches_mut(matches)
    }
}

impl<T: Subcommand> Subcommand for CliCommands<T> {
    fn augment_subcommands(parent: Command) -> Command {
        CliGroups::register(parent, T::augment_subcommands)
    }

    fn augment_subcommands_for_update(parent: Command) -> Command {
        CliGroups::register(parent, T::augment_subcommands_for_update)
    }

    fn has_subcommand(name: &str) -> bool {
        T::has_subcommand(name)
    }
}

type Declare = fn(Command) -> Command;

/// Deriving one level registers factories for its immediate children. The policy walk
/// then expands each factory at its actual clap path, including children it will hide.
#[derive(Default)]
pub(super) struct CliGroups(Vec<(String, Declare)>);

thread_local! {
    static GROUPS: RefCell<Option<CliGroups>> = const { RefCell::new(None) };
}

struct Capture(Option<CliGroups>);

impl Drop for Capture {
    fn drop(&mut self) {
        GROUPS.set(self.0.take());
    }
}

impl CliGroups {
    pub(super) fn capture(build: impl FnOnce() -> Command) -> (Command, Self) {
        let _scope = Capture(GROUPS.replace(Some(Self::default())));
        let command = build();
        (command, GROUPS.take().expect("active CLI group capture"))
    }

    fn register(parent: Command, declare: Declare) -> Command {
        let captured = GROUPS.with_borrow_mut(|groups| {
            let Some(groups) = groups else { return false };
            groups.0.push((parent.get_name().to_owned(), declare));
            true
        });
        if captured { parent } else { declare(parent) }
    }

    fn take(&mut self, name: &str) -> Option<Declare> {
        let index = self.0.iter().position(|(parent, _)| parent == name)?;
        Some(self.0.swap_remove(index).1)
    }

    pub(super) fn finish(self, path: &[String]) -> Result<(), Error> {
        if let Some((name, _)) = self.0.first() {
            return Err(Error::raw(
                ErrorKind::InvalidValue,
                format!(
                    "unmatched CliCommands declaration for {name} under {}",
                    path.join(" ")
                ),
            ));
        }
        Ok(())
    }

    /// Expand native subcommand groups and apply the whitelist to published commands.
    pub(super) fn expand(
        &mut self,
        command: &mut Command,
        path: &mut Vec<String>,
        selection: Option<&CliSelection>,
        options: &mut CliOptionFilter,
        inherited: &[Id],
    ) -> Result<(), Error> {
        if command.has_subcommands() {
            return Err(Error::raw(
                ErrorKind::InvalidValue,
                format!(
                    "subcommands of {} require a CliCommands declaration",
                    path.join(" ")
                ),
            ));
        }
        let globals = match selection {
            Some(policy) => options.select_options(policy, command, path, inherited)?,
            None => Cow::Borrowed(inherited),
        };
        let Some(declare) = self.take(command.get_name()) else {
            return selection.map_or(Ok(()), |policy| policy.validate_names(command, path));
        };

        // Keep the native parent, including its arguments and settings, for the projection.
        let parent = selection.map(|policy| (policy, mem::take(command)));
        let (declared, mut children) = CliGroups::capture(|| declare(mem::take(command)));
        *command = declared;
        if let Some(policy) = selection {
            policy.validate_names(command, path)?;
        }
        for child in command.get_subcommands_mut() {
            let name = child.get_name();
            let child_policy = selection.and_then(|policy| policy.child(name));
            path.push(name.to_owned());
            children.expand(child, path, child_policy, options, &globals)?;
            path.pop();
        }
        children.finish(path)?;
        if let Some((policy, parent)) = parent {
            *command = parent.subcommands(
                command
                    .get_subcommands_mut()
                    .filter(|child| policy.enabled.iter().any(|name| name == child.get_name()))
                    .map(mem::take),
            );
        }
        Ok(())
    }
}

impl CliSelection {
    fn child(&self, name: &str) -> Option<&Self> {
        self.enabled
            .iter()
            .any(|allowed| allowed == name)
            .then(|| self.children.get(name).unwrap_or(Self::empty()))
    }

    fn validate_names(&self, command: &Command, path: &[String]) -> Result<(), Error> {
        let invalid = |message: String| {
            Error::raw(
                ErrorKind::InvalidValue,
                format!("invalid whitelist.toml for {}: {message}", path.join(" ")),
            )
        };
        let mut allowed = BTreeSet::new();
        for name in &self.enabled {
            if !command
                .get_subcommands()
                .any(|child| child.get_name() == name)
            {
                return Err(invalid(format!("unknown subcommand {name}")));
            }
            if !allowed.insert(name.as_str()) {
                return Err(invalid(format!("duplicate subcommand {name}")));
            }
        }
        if let Some(name) = self
            .children
            .keys()
            .find(|name| !allowed.contains(name.as_str()))
        {
            return Err(invalid(format!(
                "subcommand table {name} is missing from the parent's enabled list"
            )));
        }
        Ok(())
    }
}
