use std::collections::BTreeSet;
use toml::{Table, Value};

use crate::policy::{SelectionDocument, SelectionNode};

/// Whitelisted fields validated against an owner-supplied configuration template.
pub struct ConfigExportFilter {
    paths: BTreeSet<String>,
}

impl ConfigExportFilter {
    /// Select editable fields from the daemon configuration whitelist.
    pub fn for_web(template: &Value) -> Result<Self, String> {
        let document = SelectionDocument::bundled()?;
        Self::from_whitelist(template, document.daemon_config()?)
    }

    /// Select the starting template for CLI presets and patches.
    pub fn project_defaults(template: Value) -> Result<Value, String> {
        let document = SelectionDocument::bundled()?;
        let whitelist = Self::from_whitelist(&template, document.daemon_config()?)?;
        if document.default.enabled {
            whitelist.project(&template)
        } else {
            Ok(template)
        }
    }

    fn from_whitelist(template: &Value, selection: &SelectionNode) -> Result<Self, String> {
        let mut filter = Self {
            paths: BTreeSet::new(),
        };
        let table = template
            .as_table()
            .ok_or("configuration template must be a table")?;
        filter.collect(table, selection, "")?;
        Ok(filter)
    }

    fn collect(
        &mut self,
        table: &Table,
        selection: &SelectionNode,
        prefix: &str,
    ) -> Result<(), String> {
        for name in selection.enabled.as_deref().unwrap_or_default() {
            let path = Self::field_path(prefix, name)?;
            let value = table.get(name).ok_or_else(|| {
                format!("config export whitelist path has no configuration template value: {path}")
            })?;
            if value.is_table() {
                return Err(format!(
                    "config export whitelist path must select a leaf or a whole array: {path}"
                ));
            }
            if self.paths.contains(&path) {
                return Err(format!("duplicate config export whitelist path: {path}"));
            }
            self.paths.insert(path);
        }
        for (name, child) in &selection.children {
            let path = Self::field_path(prefix, name)?;
            let child_table = table.get(name).and_then(Value::as_table).ok_or_else(|| {
                format!("config export whitelist path must name a configuration table: {path}")
            })?;
            self.collect(child_table, child, &path)?;
        }
        Ok(())
    }

    fn field_path(prefix: &str, name: &str) -> Result<String, String> {
        let path = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}.{name}")
        };
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return Err(format!(
                "invalid config export whitelist field name {name:?} in path {path:?}"
            ));
        }
        Ok(path)
    }

    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.paths.iter().map(String::as_str)
    }

    pub fn allows(&self, path: &str) -> bool {
        self.paths.contains(path)
    }

    /// Select fields in document order without normalizing into a full runtime configuration.
    pub fn project(&self, document: &Value) -> Result<Value, String> {
        for path in &self.paths {
            Self::lookup(document, path)
                .ok_or_else(|| format!("selected configuration field is missing: {path}"))?;
        }
        let table = document
            .as_table()
            .ok_or_else(|| "configuration projection requires a table".to_string())?;
        Ok(Value::Table(self.project_table(table, "")))
    }

    fn project_table(&self, table: &Table, prefix: &str) -> Table {
        let mut selected = Table::new();
        for (key, value) in table {
            let path = if prefix.is_empty() {
                key.to_owned()
            } else {
                format!("{prefix}.{key}")
            };
            if let Some(table) = value.as_table() {
                let projected = self.project_table(table, &path);
                if !projected.is_empty() {
                    selected.insert(key.clone(), Value::Table(projected));
                }
            } else if self.allows(&path) {
                selected.insert(key.clone(), value.clone());
            }
        }
        selected
    }

    fn lookup<'a>(document: &'a Value, path: &str) -> Option<&'a Value> {
        path.split('.')
            .try_fold(document, |value, part| value.as_table()?.get(part))
    }
}
