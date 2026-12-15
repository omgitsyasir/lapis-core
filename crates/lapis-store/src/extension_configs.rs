//! The `extension_configs` table: each extension's config, by id. Not in the settings, and
//! kept when the extension is uninstalled.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde_json::Value;

use crate::codec::time_to_text;
use crate::{Result, Store};

impl Store {
    /// The stored config of extension `id` (any case), if any.
    pub fn extension_config(&self, id: &str) -> Result<Option<Value>> {
        let json: Option<String> = self.read(|tx| {
            Ok(tx
                .query_row(
                    "SELECT value FROM extension_configs WHERE id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .optional()?)
        })?;
        Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
    }

    /// Replaces the config of extension `id`; a row under another spelling of it goes too.
    /// Callers strip secrets first: whatever is given is written as is.
    pub fn set_extension_config(&self, id: &str, value: &Value) -> Result<()> {
        let json = serde_json::to_string(value)?;
        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO extension_configs (id, value, updated_at)
                 VALUES (?1, ?2, ?3)",
                params![id, json, time_to_text(Utc::now())],
            )?;
            Ok(())
        })
    }
}

#[cfg(test)]
#[path = "extension_configs_tests.rs"]
mod tests;
