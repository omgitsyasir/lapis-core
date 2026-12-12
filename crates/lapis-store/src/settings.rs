//! The `settings` table: JSON values by key.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::codec::time_to_text;
use crate::{Result, Store};

impl Store {
    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let json = serde_json::to_string(value)?;

        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
                params![key, json, time_to_text(Utc::now())],
            )?;
            Ok(())
        })
    }

    pub fn setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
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
    pub fn setting_keys(&self, prefix: &str) -> Result<Vec<String>> {
        self.read(|tx| {
            let mut statement = tx.prepare(
                "SELECT key FROM settings WHERE substr(key, 1, length(?1)) = ?1 ORDER BY key",
            )?;
            let keys = statement.query_map([prefix], |row| row.get(0))?;
            Ok(keys.collect::<rusqlite::Result<_>>()?)
        })
    }

    pub fn remove_setting(&self, key: &str) -> Result<bool> {
        self.write(|tx| Ok(tx.execute("DELETE FROM settings WHERE key = ?1", [key])? > 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_overwrites_and_removes() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.setting::<u32>("limit").unwrap(), None);

        store.set_setting("limit", &1u32).unwrap();
        store.set_setting("limit", &2u32).unwrap();
        assert_eq!(store.setting::<u32>("limit").unwrap(), Some(2));
        assert!(store.setting::<String>("limit").is_err());

        assert!(store.remove_setting("limit").unwrap());
        assert!(!store.remove_setting("limit").unwrap());
    }

    #[test]
    fn lists_keys_by_exact_prefix() {
        let store = Store::open_in_memory().unwrap();
        for key in ["a_b.2", "a_b.1", "axb.1", "A_B.1", "a_", "%"] {
            store.set_setting(key, &0u32).unwrap();
        }

        assert_eq!(store.setting_keys("a_b.").unwrap(), ["a_b.1", "a_b.2"]);
        assert_eq!(store.setting_keys("%").unwrap(), ["%"]);
        assert!(store.setting_keys("none").unwrap().is_empty());
    }
}
