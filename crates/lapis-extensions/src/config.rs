//! Each extension's config: what its manifest's `configSchema` allows, stored in
//! `records.db` with secrets stripped. Secrets are in the keychain (see `secrets.rs`).

use lapis_domain::{
    ConfigProblem, config_change_problems, split_secrets, with_defaults, without_secrets,
};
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
    /// The JSON pointers of the secrets that are stored, sorted; `[]` without secret fields
    /// or when the keychain can't be read.
    pub secrets_set: Vec<String>,
    /// `false` when the schema declares a secret and the keychain couldn't be read.
    pub secret_store_available: bool,
}

impl ExtensionManager {
    /// The config of the installed extension `id` (any case).
    pub fn extension_config(&self, id: &str) -> Result<ExtensionConfig> {
        let record = self.record(id)?;
        let schema = self.config_schema(&record.id);
        let value = self.effective_config(&record.id, schema.as_ref())?;
        let (secrets_set, secret_store_available) =
            match self.stored_secrets(&record.id, schema.as_ref()) {
                Ok(stored) => (stored.into_keys().collect(), true),
                Err(ExtensionError::SecretStoreUnavailable(_)) => (Vec::new(), false),
                Err(other) => return Err(other),
            };
        Ok(ExtensionConfig {
            schema,
            value,
            secrets_set,
            secret_store_available,
        })
    }

    /// Checks `value` against the extension's schema and stores it without its secrets.
    /// A secret given as a string is set in the keychain, one given as `null` is cleared,
    /// and an absent one is left as it is. Returns the extension's recorded id. Nothing is
    /// stored when the check fails, nor when the keychain refuses a change
    /// ([`ExtensionError::SecretStoreUnavailable`]).
    pub fn set_extension_config(&self, id: &str, value: &Value) -> Result<String> {
        let record = self.record(id)?;
        let Some(schema) = self.config_schema(&record.id) else {
            return Err(ExtensionError::NoConfig(record.id));
        };
        let (checked, changes) = split_secrets(&schema, value);
        let stored = self
            .store
            .extension_config(&record.id)?
            .unwrap_or_else(|| Value::Object(Map::new()));
        let mut problems = config_change_problems(&schema, &stored, &checked);
        if problems.is_empty() && !value.is_object() {
            problems.push(ConfigProblem {
                path: "/".to_owned(),
                reason: "must be an object".to_owned(),
            });
        }
        if !problems.is_empty() {
            let paths = paths_of(&problems);
            let problems = problems.iter().map(ToString::to_string).collect();
            return Err(ExtensionError::InvalidConfig {
                id: record.id,
                problems: listed(problems),
                paths,
            });
        }
        self.apply_secrets(&record.id, &changes)?;
        let kept = without_secrets(&schema, &checked);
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

/// The distinct paths of `problems`, in order.
pub(crate) fn paths_of(problems: &[ConfigProblem]) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for problem in problems {
        if !paths.contains(&problem.path) {
            paths.push(problem.path.clone());
        }
    }
    paths
}

/// At most [`MAX_LISTED`] problems, with a note of how many more there were.
pub(crate) fn listed(mut problems: Vec<String>) -> Vec<String> {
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
