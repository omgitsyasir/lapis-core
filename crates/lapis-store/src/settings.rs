//! The `settings` table: JSON values by key. Every key comes from the registry in
//! `lapis-domain` (`settings_keys.rs`): the public calls take only [`SettingKey`] /
//! [`SettingName`] handles or a [`PrefixSetting`], never a free-form string.

use chrono::Utc;
use lapis_domain::{PrefixSetting, SettingKey, SettingName};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::codec::time_to_text;
use crate::{Result, Store};

impl Store {
    pub fn set_setting<T: Serialize>(&self, key: &SettingKey<T>, value: &T) -> Result<()> {
        self.set_raw_setting(key.as_str(), value)
    }

    pub fn setting<T: DeserializeOwned>(&self, key: &SettingKey<T>) -> Result<Option<T>> {
        self.raw_setting(key.as_str())
    }

    /// The keys under `spec`'s prefix whose suffix starts with `scope`, taken literally, in
    /// order. An empty `scope` lists the whole prefix.
    pub fn setting_keys(&self, spec: &PrefixSetting, scope: &str) -> Result<Vec<SettingName>> {
        let wanted = format!("{}{scope}", spec.prefix());
        let keys = self.raw_setting_keys(&wanted)?;
        Ok(keys
            .iter()
            .filter_map(|key| SettingName::from_listed(spec, key))
            .collect())
    }

    pub fn remove_setting(&self, name: &SettingName) -> Result<bool> {
        let key = name.as_str();
        self.write(|tx| Ok(tx.execute("DELETE FROM settings WHERE key = ?1", [key])? > 0))
    }

    /// Every stored key, in order, whether the registry knows it or not. For diagnostics and
    /// tests; reading or writing still goes through a handle.
    pub fn all_setting_keys(&self) -> Result<Vec<String>> {
        self.raw_setting_keys("")
    }

    pub(crate) fn set_raw_setting<T: Serialize + ?Sized>(
        &self,
        key: &str,
        value: &T,
    ) -> Result<()> {
        let json = serde_json::to_string(value)?;
        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
                params![key, json, time_to_text(Utc::now())],
            )?;
            Ok(())
        })
    }

    pub(crate) fn raw_setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let json: Option<String> = self.read(|tx| {
            Ok(tx
                .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                    row.get(0)
                })
                .optional()?)
        })?;

        Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
    }

    /// The keys that start with `prefix`, taken literally, in order.
    pub(crate) fn raw_setting_keys(&self, prefix: &str) -> Result<Vec<String>> {
        self.read(|tx| {
            let mut statement = tx.prepare(
                "SELECT key FROM settings WHERE substr(key, 1, length(?1)) = ?1 ORDER BY key",
            )?;
            let keys = statement.query_map([prefix], |row| row.get(0))?;
            Ok(keys.collect::<rusqlite::Result<_>>()?)
        })
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
