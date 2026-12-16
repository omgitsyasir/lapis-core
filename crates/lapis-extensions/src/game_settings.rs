//! What an extension lets a game override: the `gameSettingsSchema` of its manifest, and the
//! plain (non-secret) config a game's settings are laid over.

use lapis_domain::game_settings_problems;
use serde_json::{Map, Value};

use crate::config::{listed, paths_of};
use crate::{ExtensionError, ExtensionManager, Result};

impl ExtensionManager {
    /// The recorded id of the installed extension `id` (any case).
    pub fn recorded_id(&self, id: &str) -> Result<String> {
        Ok(self.record(id)?.id)
    }

    /// The recorded id and `gameSettingsSchema` of the extension `id`. Errors:
    /// [`ExtensionError::NotFound`], and [`ExtensionError::NoGameSettings`] when the loaded
    /// manifest declares none or its package isn't loaded.
    pub fn game_settings_schema(&self, id: &str) -> Result<(String, Value)> {
        let record = self.record(id)?;
        let schema = {
            let scan = self.lock();
            scan.as_ref()
                .and_then(|scan| scan.find(&record.id))
                .and_then(|scanned| scanned.package.manifest.game_settings_schema.clone())
        };
        match schema {
            Some(schema) => Ok((record.id, schema)),
            None => Err(ExtensionError::NoGameSettings(record.id)),
        }
    }

    /// Checks the `submitted` settings of a game against the extension's schema; only keys
    /// that differ from `stored` are checked. Returns the recorded id.
    pub fn check_game_settings(
        &self,
        id: &str,
        stored: &Map<String, Value>,
        submitted: &Map<String, Value>,
    ) -> Result<String> {
        let (id, schema) = self.game_settings_schema(id)?;
        let problems = game_settings_problems(&schema, stored, submitted);
        if problems.is_empty() {
            return Ok(id);
        }
        let paths = paths_of(&problems);
        let problems = problems.iter().map(ToString::to_string).collect();
        Err(ExtensionError::InvalidGameSettings {
            id,
            problems: listed(problems),
            paths,
        })
    }

    /// The recorded id and the config a game's settings are laid over: the stored config
    /// with the `configSchema` defaults filled in and secrets left out; `{}` without a
    /// schema. Never reads the keychain.
    pub fn plain_config(&self, id: &str) -> Result<(String, Map<String, Value>)> {
        let record = self.record(id)?;
        let schema = self.config_schema(&record.id);
        let config = match self.effective_config(&record.id, schema.as_ref())? {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        Ok((record.id, config))
    }
}

#[cfg(test)]
#[path = "game_settings_tests.rs"]
mod tests;
