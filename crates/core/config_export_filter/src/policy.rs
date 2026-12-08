use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct SelectionDocument {
    pub(super) default: Switch,
    #[serde(flatten)]
    programs: BTreeMap<String, ProgramPolicy>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Switch {
    pub(super) enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProgramPolicy {
    config: Option<SelectionNode>,
    cli: Option<CliSelection>,
}

#[derive(Default, Deserialize)]
pub(super) struct SelectionNode {
    pub(super) enabled: Option<Vec<String>>,
    #[serde(flatten)]
    pub(super) children: BTreeMap<String, SelectionNode>,
}

#[derive(Default, Deserialize)]
pub(super) struct CliSelection {
    #[serde(default)]
    pub(super) enabled: Vec<String>,
    #[serde(default)]
    pub(super) options: Vec<String>,
    #[serde(flatten)]
    pub(super) children: BTreeMap<String, CliSelection>,
}

impl SelectionDocument {
    const PROGRAMS: [&str; 8] = [
        "actrail-sb",
        "actrail-vsock-gateway",
        "actrailcluster",
        "actrailctl",
        "actraild",
        "actraild-alert-proxy",
        "actrailviewer",
        "actrailweb",
    ];

    pub(super) fn bundled() -> Result<&'static Self, String> {
        static DOCUMENT: LazyLock<Result<SelectionDocument, String>> = LazyLock::new(|| {
            let document: SelectionDocument = toml::from_str(include_str!("../whitelist.toml"))
                .map_err(|error| format!("invalid whitelist.toml: {error}"))?;
            for (name, program) in &document.programs {
                SelectionDocument::program_name(name)?;
                if program.config.is_some() && name != "actraild" {
                    return Err(format!("invalid whitelist.toml table: {name}.config"));
                }
            }
            document.daemon_config()?;
            Ok(document)
        });
        DOCUMENT.as_ref().map_err(Clone::clone)
    }

    pub(super) fn daemon_config(&self) -> Result<&SelectionNode, String> {
        self.programs
            .get("actraild")
            .and_then(|p| p.config.as_ref())
            .ok_or_else(|| "missing whitelist.toml table: actraild.config".to_owned())
    }

    pub(super) fn program_name(name: &str) -> Result<&'static str, String> {
        Self::PROGRAMS
            .into_iter()
            .find(|known| *known == name)
            .ok_or_else(|| format!("unknown CLI program: {name}"))
    }

    pub(super) fn cli(&self, name: &str) -> Option<&CliSelection> {
        self.programs.get(name).and_then(|p| p.cli.as_ref())
    }
}

impl CliSelection {
    pub(super) fn empty() -> &'static Self {
        static EMPTY: CliSelection = CliSelection {
            enabled: Vec::new(),
            options: Vec::new(),
            children: BTreeMap::new(),
        };
        &EMPTY
    }
}
