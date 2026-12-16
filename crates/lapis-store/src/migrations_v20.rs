//! Schema version 20: what merging received ops needs (`protocol/v1/lapis-sync.md` §3).
//! `game_records` may hold two records with one canonical id (§3.7), aliases and save conflicts
//! get tables, and the op log gets the indexes the merge reads by.
//!
//! Rebuilding `game_records` needs `foreign_keys` off, or dropping it would cascade into every
//! child table; `Store` opens with it off, migrates, checks the keys and then turns it on.

pub(crate) const V20: &str = "
CREATE TABLE game_records_new (
    id           TEXT PRIMARY KEY,
    canonical_id TEXT NOT NULL,
    title        TEXT NOT NULL,
    document     TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
);
INSERT INTO game_records_new (id, canonical_id, title, document, created_at, updated_at)
    SELECT id, canonical_id, title, document, created_at, updated_at FROM game_records;
DROP TABLE game_records;
ALTER TABLE game_records_new RENAME TO game_records;
CREATE INDEX game_records_canonical ON game_records(canonical_id COLLATE NOCASE);

-- The current alias of a record. No foreign key: either record may come and go.
CREATE TABLE game_aliases (
    alias_id TEXT PRIMARY KEY,
    into_id  TEXT NOT NULL
);

CREATE TABLE save_conflicts (
    id          TEXT PRIMARY KEY,
    game_id     TEXT NOT NULL REFERENCES game_records(id) ON DELETE CASCADE,
    heads       TEXT NOT NULL,
    detected_at TEXT NOT NULL
);
CREATE INDEX save_conflicts_game ON save_conflicts(game_id);

CREATE INDEX sync_ops_value_game ON sync_ops(kind, json_extract(op, '$.value.gameId'));
CREATE INDEX sync_ops_pending ON sync_ops(applied) WHERE applied = 0;
";
