//! Schema version 14. Kept apart from `migrations.rs` only for size.

/// Each extension's config, as JSON validated against its manifest's `configSchema`, with
/// secrets already stripped. Kept when the extension is uninstalled, so a reinstall finds it.
pub(crate) const V14: &str = "
CREATE TABLE extension_configs (
    id         TEXT PRIMARY KEY COLLATE NOCASE,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
";
