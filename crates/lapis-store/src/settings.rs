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
}
