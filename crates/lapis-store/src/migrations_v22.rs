//! Schema version 22: the sync instances of `Remote` extensions (`protocol/v1/lapis-sync.md`
//! §5.2, §6). An instance's `config` never holds a secret; those are in the OS keychain.

pub(crate) const V22: &str = "
CREATE TABLE sync_remotes (
    remote_id    TEXT PRIMARY KEY,
    extension_id TEXT NOT NULL,
    name         TEXT NOT NULL,
    datasets     TEXT NOT NULL,
    config       TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
);
CREATE INDEX sync_remotes_extension ON sync_remotes(lower(extension_id));

-- Blobs an instance refused as too large: never offered to it again.
CREATE TABLE sync_remote_unpushable (
    remote_id  TEXT NOT NULL REFERENCES sync_remotes(remote_id) ON DELETE CASCADE,
    hash       TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    marked_at  TEXT NOT NULL,
    PRIMARY KEY (remote_id, hash)
);
";

#[cfg(test)]
#[path = "migrations_v22_tests.rs"]
mod tests;
