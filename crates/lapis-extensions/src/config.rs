//! Each extension's config: what its manifest's `configSchema` allows, stored in
//! `records.db` with secrets stripped.

use lapis_domain::{validate_config, with_defaults, without_secrets};
use serde_json::{Map, Value};

use crate::{ExtensionError, ExtensionManager, Result};

/// The most problems an [`ExtensionError::InvalidConfig`] message lists.
const MAX_LISTED: usize = 20;

/// An extension's config schema and its effective config.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtensionConfig {
    /// The manifest's `configSchema`; `None` when it declares none or its package isn't loaded.
    pub schema: Option<Value>,
    /// The stored config with the schema's defaults filled in and secrets left out; `{}`
    /// without a schema.
    pub value: Value,
}

impl ExtensionManager {
    /// The config of the installed extension `id` (any case).
    pub fn extension_config(&self, id: &str) -> Result<ExtensionConfig> {
        let record = self.record(id)?;
        let schema = self.config_schema(&record.id);
        let value = self.effective_config(&record.id, schema.as_ref())?;
        Ok(ExtensionConfig { schema, value })
    }

    /// Checks `value` against the extension's schema and stores it without its secrets.
    /// Returns the extension's recorded id. Nothing is stored when it fails.
    pub fn set_extension_config(&self, id: &str, value: &Value) -> Result<String> {
        let record = self.record(id)?;
        let Some(schema) = self.config_schema(&record.id) else {
            return Err(ExtensionError::NoConfig(record.id));
        };
        let mut problems = validate_config(&schema, value);
        if problems.is_empty() && !value.is_object() {
            problems.push("/: must be an object".to_owned());
        }
        if !problems.is_empty() {
            return Err(ExtensionError::InvalidConfig {
                id: record.id,
                problems: listed(problems),
            });
        }
        let kept = without_secrets(&schema, value);
        self.store.set_extension_config(&record.id, &kept)?;
        Ok(record.id)
    }

    /// The loaded package's `configSchema`.
    pub(crate) fn config_schema(&self, id: &str) -> Option<Value> {
        let scan = self.lock();
        let scanned = scan.as_ref()?.find(id)?;
        scanned.package.manifest.config_schema.clone()
    }

    /// What the extension is given: stored config, defaults filled, secrets stripped.
    pub(crate) fn effective_config(&self, id: &str, schema: Option<&Value>) -> Result<Value> {
        let Some(schema) = schema else {
            return Ok(Value::Object(Map::new()));
        };
        let stored = self.store.extension_config(id)?;
        let stored = stored.unwrap_or_else(|| Value::Object(Map::new()));
        Ok(without_secrets(schema, &with_defaults(schema, &stored)))
    }
}

/// At most [`MAX_LISTED`] problems, with a note of how many more there were.
fn listed(mut problems: Vec<String>) -> Vec<String> {
    if problems.len() > MAX_LISTED {
        let more = problems.len() - MAX_LISTED;
        problems.truncate(MAX_LISTED);
        problems.push(format!("and {more} more"));
    }
    problems
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
