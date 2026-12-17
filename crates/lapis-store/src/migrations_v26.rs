//! Schema version 26: the synced friend records (Since 0.1.0-beta.12,
//! `protocol/v1/lapis-identity.md` §16.1). `friend_fields` is a projection of the `friend` ops
//! in the op log: one row per field that currently has a value. A user with no row has no
//! record.
//!
//! `pending_forgets` is this device's own: the peers its transport has still to forget. It is
//! no projection and is never synced.

pub(crate) const V26: &str = "
CREATE TABLE friend_fields (
    user_id TEXT NOT NULL,
    field   TEXT NOT NULL,
    value   TEXT NOT NULL,
    hlc     TEXT NOT NULL,
    PRIMARY KEY (user_id, field)
);
CREATE TABLE pending_forgets (
    seq            INTEGER PRIMARY KEY AUTOINCREMENT,
    transport_kind TEXT    NOT NULL,
    transport_id   TEXT    NOT NULL,
    user_id        TEXT    NOT NULL,
    cause          TEXT    NOT NULL,
    paired         INTEGER NOT NULL,
    lifts_ms       INTEGER,
    at_ms          INTEGER NOT NULL,
    UNIQUE (transport_kind, transport_id, user_id)
);
";

#[cfg(test)]
#[path = "migrations_v26_tests.rs"]
mod tests;
