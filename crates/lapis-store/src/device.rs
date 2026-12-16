//! This device's identity: the one id its ops and playtime are written under.

use lapis_domain::device_id_key;
use rusqlite::{OptionalExtension, Transaction, params};
use uuid::Uuid;

use crate::codec::time_to_text;
use crate::{Result, Store};

impl Store {
    /// `engine.deviceId`: stored on first use as a lowercase hyphenated UUID v4, and the same
    /// value ever after.
    pub fn device_id(&self) -> Result<String> {
        self.write(device_id_in)
    }
}

/// [`Store::device_id`] inside a caller's write transaction.
pub(crate) fn device_id_in(tx: &Transaction<'_>) -> Result<String> {
    let key = device_id_key();
    let stored: Option<String> = tx
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [key.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(json) = stored {
        return Ok(serde_json::from_str(&json)?);
    }
    let id = Uuid::new_v4().to_string();
    tx.execute(
        "INSERT OR REPLACE INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
        params![
            key.as_str(),
            serde_json::to_string(&id)?,
            time_to_text(chrono::Utc::now())
        ],
    )?;
    Ok(id)
}

#[cfg(test)]
#[path = "device_tests.rs"]
mod tests;
