//! Schema version 25: the cache of friends' signed documents (Since 0.1.0-beta.11,
//! `protocol/v1/lapis-identity.md` §9). None of these tables is ever synced or written to the
//! op log: each device learns the documents from its own contacts. The store verifies no
//! signature; every row it is given is already verified.

pub(crate) const V25: &str = "
-- The users whose documents are accepted, with the key their signatures verify against.
CREATE TABLE document_peers (
    user_id     TEXT PRIMARY KEY,
    public_key  BLOB NOT NULL,
    added_at_ms INTEGER NOT NULL
);

-- The newest accepted document of each kind per user: `doc` is the sanitized form the API
-- reads, `envelope` the verified original a relay hands over (NULL after a re-key).
CREATE TABLE friend_documents (
    user_id        TEXT NOT NULL,
    kind           TEXT NOT NULL CHECK (kind IN ('profile', 'presence', 'stats', 'revokedTokens')),
    version        TEXT NOT NULL,
    issued_at_ms   INTEGER NOT NULL,
    received_at_ms INTEGER NOT NULL,
    via_relay      INTEGER NOT NULL DEFAULT 0,
    doc            TEXT NOT NULL,
    envelope       TEXT,
    PRIMARY KEY (user_id, kind)
);

-- One avatar per user: the hash of the bytes held in the blob store.
CREATE TABLE friend_avatars (
    user_id        TEXT PRIMARY KEY,
    hash           TEXT NOT NULL,
    received_at_ms INTEGER NOT NULL
);

-- A key rotation a friend announced and the user has not accepted yet.
CREATE TABLE pending_rotations (
    old_user_id    TEXT PRIMARY KEY,
    new_user_id    TEXT NOT NULL,
    new_public_key BLOB NOT NULL,
    at_ms          INTEGER NOT NULL,
    version        TEXT NOT NULL,
    seen_at_ms     INTEGER NOT NULL,
    envelope       TEXT NOT NULL
);
";

#[cfg(test)]
#[path = "migrations_v25_tests.rs"]
mod tests;
