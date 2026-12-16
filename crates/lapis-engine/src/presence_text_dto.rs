//! The host call `presence_text` and its answer (Since 0.1.0-beta.10).

use lapis_domain::{PresenceTable, PresenceText};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{LapisEngine, Result};

/// A fallback table: the texts in another language, which the player's language lacks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceTableDto {
    pub language: String,
    pub tokens: std::collections::BTreeMap<String, String>,
}

/// The texts a metadata provider has for showing a game in a status line: what a `Service`
/// gets from `getPresenceText`. Every string is untrusted display text, scrubbed of the
/// extension's secrets. Since 0.1.0-beta.10.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceTextDto {
    /// The metadata namespace that answered, like `example`.
    pub provider: String,
    /// How the tokens are to be read, as the provider named it.
    pub format: String,
    /// The language of `tokens`.
    pub language: String,
    pub tokens: std::collections::BTreeMap<String, String>,
    /// Texts in another language, for what `tokens` lacks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<PresenceTableDto>,
    /// When the provider fetched the texts, in Unix milliseconds, as it said.
    pub fetched_at_ms: i64,
    /// How long the engine keeps them, in seconds (at most 7 days).
    pub max_age_seconds: u64,
}

impl PresenceTextDto {
    pub(crate) fn of(provider: &str, text: PresenceText) -> Self {
        let fallback = text
            .fallback
            .map(|PresenceTable { language, tokens }| PresenceTableDto { language, tokens });
        Self {
            provider: provider.to_owned(),
            format: text.format,
            language: text.language,
            tokens: text.tokens,
            fallback,
            fetched_at_ms: text.fetched_at_ms,
            max_age_seconds: text.max_age_seconds,
        }
    }
}

impl LapisEngine {
    /// The texts for showing game `game_id` in `language` (a BCP 47 tag), from the first
    /// metadata provider of the game that has any, or `None`. Answers come from a
    /// device-local cache: a fresh entry at once, an expired one at once while it is
    /// refreshed in the background, and with none the first fetch is waited for at most 10
    /// seconds (it finishes into the cache). Errors: `game.notFound`,
    /// `engine.invalidLanguageTag`. Since 0.1.0-beta.10.
    pub async fn presence_text(
        &self,
        game_id: Uuid,
        language: &str,
    ) -> Result<Option<PresenceTextDto>> {
        let language = language.to_owned();
        self.run(
            |inner| async move { crate::presence_text::lookup(&inner, game_id, &language).await },
        )
        .await
    }
}
