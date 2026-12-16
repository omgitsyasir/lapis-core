//! Schema version 23: the presence-text cache (Since 0.1.0-beta.10). Device-local: never in
//! the op log, never exported, never synced.

pub(crate) const V23: &str = "
CREATE TABLE presence_text_cache (
    provider        TEXT NOT NULL,
    external_id     TEXT NOT NULL,
    language        TEXT NOT NULL,
    document        TEXT NOT NULL,
    stored_at_ms    INTEGER NOT NULL,
    max_age_seconds INTEGER NOT NULL,
    PRIMARY KEY (provider, external_id, language)
);
";

#[cfg(test)]
#[path = "migrations_v23_tests.rs"]
mod tests;
