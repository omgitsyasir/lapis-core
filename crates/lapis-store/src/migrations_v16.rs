//! Schema version 16: where each extension's keychain secrets are. Kept apart from
//! `migrations.rs` only for size.

/// One row per keychain account (a JSON pointer like `/webApiKey`) an extension has stored a
/// secret under, so that uninstalling can delete them all: the keychain can't list them.
/// Pointers only, never values.
pub(crate) const V16: &str = "
CREATE TABLE extension_secrets (
    id         TEXT NOT NULL COLLATE NOCASE,
    pointer    TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (id, pointer)
);
";
