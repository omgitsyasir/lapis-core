//! The `presence_text_cache` table: what metadata providers answered to `presenceText`, per
//! (provider, externalId, language). Device-local: no op, no event, never synced.
//! Since 0.1.0-beta.10.

use lapis_domain::PresenceText;
use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// One cached answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenceCacheRow {
    /// The metadata namespace.
    pub provider: String,
    /// The provider's id for the game, as given.
    pub external_id: String,
    /// The requested language tag.
    pub language: String,
    /// What the provider answered (an empty one is a negative result).
    pub text: PresenceText,
    /// When it was stored, in Unix milliseconds on this device.
    pub stored_at_ms: i64,
    /// How long it is good for, in seconds.
    pub max_age_seconds: u64,
}

impl Store {
    /// The cached answer for the key, if any. `provider` and `language` match in any case.
    /// A document that no longer parses reads as `None`.
    pub fn presence_text(
        &self,
        provider: &str,
        external_id: &str,
        language: &str,
    ) -> Result<Option<PresenceCacheRow>> {
        let row: Option<(String, i64, i64)> = self.read(|tx| {
            Ok(tx
                .query_row(
                    "SELECT document, stored_at_ms, max_age_seconds FROM presence_text_cache \
                     WHERE provider = ?1 AND external_id = ?2 AND language = ?3",
                    params![
                        provider.to_lowercase(),
                        external_id,
                        language.to_lowercase()
                    ],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?)
        })?;
        Ok(row.and_then(|(document, stored_at_ms, max_age)| {
            let text = serde_json::from_str(&document).ok()?;
            Some(PresenceCacheRow {
                provider: provider.to_lowercase(),
                external_id: external_id.to_owned(),
                language: language.to_lowercase(),
                text,
                stored_at_ms,
                max_age_seconds: u64::try_from(max_age).unwrap_or(0),
            })
        }))
    }

    /// Stores `row`, replacing the one under its key.
    pub fn put_presence_text(&self, row: &PresenceCacheRow) -> Result<()> {
        let document = serde_json::to_string(&row.text)?;
        let max_age = i64::try_from(row.max_age_seconds).unwrap_or(i64::MAX);
        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO presence_text_cache \
                 (provider, external_id, language, document, stored_at_ms, max_age_seconds) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    row.provider.to_lowercase(),
                    row.external_id,
                    row.language.to_lowercase(),
                    document,
                    row.stored_at_ms,
                    max_age
                ],
            )?;
            Ok(())
        })
    }
}

#[cfg(test)]
#[path = "presence_cache_tests.rs"]
mod tests;
