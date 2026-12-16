//! Presence text: the localized strings a metadata provider supplies so a service can word
//! "what the player is doing" in the host's language (`protocol/v1/lapis-extension-sidecar.md`,
//! `presenceText`). Since 0.1.0-beta.10.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Most tokens in one table.
pub const MAX_PRESENCE_TOKENS: usize = 4096;
/// Longest token name, in bytes.
pub const MAX_TOKEN_NAME: usize = 128;
/// Longest token value, in bytes.
pub const MAX_TOKEN_VALUE: usize = 1024;
/// Longest provider answer, in bytes.
pub const MAX_PRESENCE_BYTES: usize = 1 << 20;
/// How long an answer is kept when the provider gives no max age, in seconds.
pub const DEFAULT_MAX_AGE: u64 = 86_400;
/// The longest an answer is kept, in seconds (7 days).
pub const MAX_MAX_AGE: u64 = 7 * 86_400;

/// One language's tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceTable {
    /// A BCP 47 tag.
    pub language: String,
    /// Token name to text.
    pub tokens: BTreeMap<String, String>,
}

/// What a provider answered to `presenceText`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceText {
    /// How the tokens are to be used; the provider's own word, never interpreted by core.
    pub format: String,
    /// The language of `tokens`.
    pub language: String,
    /// Token name to text.
    pub tokens: BTreeMap<String, String>,
    /// A second table (usually English) for tokens missing from `tokens`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<PresenceTable>,
    /// When the provider fetched it, in Unix milliseconds, as the provider gave it.
    pub fetched_at_ms: i64,
    /// How long the answer is good for, in seconds (already capped).
    pub max_age_seconds: u64,
}

fn table_within_limits(tokens: &BTreeMap<String, String>) -> bool {
    tokens.len() <= MAX_PRESENCE_TOKENS
        && tokens
            .iter()
            .all(|(name, value)| name.len() <= MAX_TOKEN_NAME && value.len() <= MAX_TOKEN_VALUE)
}

impl PresenceText {
    /// Whether each table has at most [`MAX_PRESENCE_TOKENS`] tokens, names within
    /// [`MAX_TOKEN_NAME`] bytes and values within [`MAX_TOKEN_VALUE`] bytes.
    pub fn within_limits(&self) -> bool {
        table_within_limits(&self.tokens)
            && self
                .fallback
                .as_ref()
                .is_none_or(|table| table_within_limits(&table.tokens))
    }

    /// Whether `tokens` or the fallback's tokens hold anything. An answer without tokens is a
    /// negative result.
    pub fn has_tokens(&self) -> bool {
        !self.tokens.is_empty()
            || self
                .fallback
                .as_ref()
                .is_some_and(|table| !table.tokens.is_empty())
    }
}

/// The max age to keep: absent gives [`DEFAULT_MAX_AGE`], zero is allowed, anything over
/// [`MAX_MAX_AGE`] becomes [`MAX_MAX_AGE`].
pub fn capped_max_age(given: Option<u64>) -> u64 {
    given.map_or(DEFAULT_MAX_AGE, |age| age.min(MAX_MAX_AGE))
}

#[cfg(test)]
#[path = "presence_text_tests.rs"]
mod tests;
