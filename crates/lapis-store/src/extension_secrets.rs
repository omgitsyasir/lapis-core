//! The `extension_secrets` table: the keychain accounts (JSON pointers) each extension has
//! stored a secret under. Never the secrets themselves.

use chrono::Utc;
use rusqlite::params;

use crate::codec::time_to_text;
use crate::{Result, Store};

impl Store {
    /// Notes that extension `id` (any case) has a secret at `pointer`.
    pub fn record_secret_pointer(&self, id: &str, pointer: &str) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO extension_secrets (id, pointer, updated_at)
                 VALUES (?1, ?2, ?3)",
                params![id, pointer, time_to_text(Utc::now())],
            )?;
            Ok(())
        })
    }

    /// Forgets one pointer of extension `id`.
    pub fn forget_secret_pointer(&self, id: &str, pointer: &str) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "DELETE FROM extension_secrets WHERE id = ?1 AND pointer = ?2",
                params![id, pointer],
            )?;
            Ok(())
        })
    }

    /// The recorded pointers of extension `id`, in order.
    pub fn secret_pointers(&self, id: &str) -> Result<Vec<String>> {
        self.read(|tx| {
            let mut statement =
                tx.prepare("SELECT pointer FROM extension_secrets WHERE id = ?1 ORDER BY pointer")?;
            let pointers = statement.query_map([id], |row| row.get(0))?;
            Ok(pointers.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Forgets every pointer of extension `id`.
    pub fn forget_secret_pointers(&self, id: &str) -> Result<()> {
        self.write(|tx| {
            tx.execute("DELETE FROM extension_secrets WHERE id = ?1", [id])?;
            Ok(())
        })
    }
}

#[cfg(test)]
#[path = "extension_secrets_tests.rs"]
mod tests;
