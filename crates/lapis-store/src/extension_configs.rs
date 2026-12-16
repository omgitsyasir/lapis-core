//! The `extension_configs` table: each extension's config, by id. Not in the settings, and
//! kept when the extension is uninstalled.

use chrono::Utc;
use lapis_domain::{OpChange, OpKind, extension_config_entity, setting_field};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::Value;

use crate::codec::time_to_text;
use crate::op_log::append_local_in;
use crate::synced_settings::write_settings_in;
use crate::{Result, Store};

impl Store {
    /// The stored config of extension `id` (any case), if any.
    pub fn extension_config(&self, id: &str) -> Result<Option<Value>> {
        self.read(|tx| row_in(tx, id))
    }

    /// Replaces the config of extension `id` (a row under another spelling of it is the
    /// same row) and appends an `extensionConfig` op for each top-level key that was added,
    /// changed or removed. Callers strip secrets first: whatever is given is written as is.
    /// Whether the stored value changed.
    pub fn set_extension_config(&self, id: &str, value: &Value) -> Result<bool> {
        self.write(|tx| {
            let old = row_in(tx, id)?;
            let old_map = old.as_ref().and_then(Value::as_object).cloned();
            let new_map = value.as_object().cloned().unwrap_or_default();
            write_row_in(tx, id, value)?;
            write_settings_in(
                tx,
                OpKind::ExtensionConfig,
                &extension_config_entity(id),
                &old_map.unwrap_or_default(),
                &new_map,
            )?;
            Ok(old.as_ref() != Some(value))
        })
    }
}

/// The row of `id` (any case) as a value.
pub(crate) fn row_in(tx: &Transaction<'_>, id: &str) -> Result<Option<Value>> {
    let json: Option<String> = tx
        .query_row(
            "SELECT value FROM extension_configs WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
}

/// Updates the row of `id` (any case), or adds it under `id`.
pub(crate) fn write_row_in(tx: &Transaction<'_>, id: &str, value: &Value) -> Result<()> {
    let json = serde_json::to_string(value)?;
    let now = time_to_text(Utc::now());
    let updated = tx.execute(
        "UPDATE extension_configs SET value = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, json, now],
    )?;
    if updated == 0 {
        tx.execute(
            "INSERT INTO extension_configs (id, value, updated_at) VALUES (?1, ?2, ?3)",
            params![id, json, now],
        )?;
    }
    Ok(())
}

/// Gives every top-level key of a stored config that has no op yet one (an upgrade from a
/// build before configs synced). Runs on every open and adds nothing the second time.
pub(crate) fn config_ops_in(tx: &Transaction<'_>) -> Result<()> {
    let rows: Vec<(String, String)> = tx
        .prepare("SELECT id, value FROM extension_configs ORDER BY id")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, json) in rows {
        let Some(map) = serde_json::from_str::<Value>(&json)?.as_object().cloned() else {
            continue;
        };
        let entity = extension_config_entity(&id);
        for (key, value) in map {
            let Some(field) = setting_field(&key) else {
                continue;
            };
            let known: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM sync_ops
                     WHERE kind = ?1 AND entity = ?2 AND field = ?3)",
                params![OpKind::ExtensionConfig.as_str(), entity, field],
                |row| row.get(0),
            )?;
            if !known {
                let change = OpChange::Set(value);
                append_local_in(tx, OpKind::ExtensionConfig, &entity, &field, change)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "extension_configs_tests.rs"]
mod tests;
