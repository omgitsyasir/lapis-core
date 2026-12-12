//! Schema versions, tracked in `PRAGMA user_version`. Never edit a shipped migration:
//! append a new one.

use rusqlite::{Connection, TransactionBehavior};

use crate::{Result, StoreError};

const MIGRATIONS: &[&str] = &[V1, V2, V3, V4, V5, V6];

const V1: &str = "
CREATE TABLE games (
    id                 TEXT PRIMARY KEY,
    canonical_id       TEXT NOT NULL UNIQUE,
    title              TEXT NOT NULL,
    state              TEXT NOT NULL,
    state_detail       TEXT,
    install_dir        TEXT,
    install_size_bytes INTEGER,
    tree_hash          TEXT,
    document           TEXT NOT NULL,
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL
);

-- Per-device totals: a grow-only counter, merged with max() so sync never conflicts.
CREATE TABLE playtime_totals (
    game_id      TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    device_id    TEXT NOT NULL,
    seconds      INTEGER NOT NULL,
    sessions     INTEGER NOT NULL,
    first_played TEXT,
    last_played  TEXT,
    PRIMARY KEY (game_id, device_id)
);

CREATE TABLE play_sessions (
    id         TEXT PRIMARY KEY,
    game_id    TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    device_id  TEXT NOT NULL,
    started_at TEXT NOT NULL,
    ended_at   TEXT
);
CREATE INDEX play_sessions_game ON play_sessions(game_id, started_at);

CREATE TABLE transfer_jobs (
    id         TEXT PRIMARY KEY,
    kind       TEXT NOT NULL,
    state      TEXT NOT NULL,
    game_id    TEXT REFERENCES games(id) ON DELETE SET NULL,
    document   TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX transfer_jobs_created ON transfer_jobs(created_at);
CREATE INDEX transfer_jobs_game ON transfer_jobs(game_id);

CREATE TABLE save_lineage (
    seq            INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    provider       TEXT NOT NULL,
    save_id        TEXT NOT NULL,
    parent_save_id TEXT,
    device_id      TEXT,
    saved_at       TEXT NOT NULL,
    recorded_at    TEXT NOT NULL,
    note           TEXT
);
CREATE INDEX save_lineage_game ON save_lineage(game_id, recorded_at);

CREATE TABLE extensions (
    id            TEXT PRIMARY KEY,
    version       TEXT NOT NULL,
    kind          TEXT NOT NULL,
    display_name  TEXT NOT NULL,
    enabled       INTEGER NOT NULL,
    is_executable INTEGER NOT NULL,
    folder        TEXT NOT NULL,
    source_key    TEXT NOT NULL,
    publisher_key TEXT,
    installed_at  TEXT NOT NULL
);

CREATE TABLE settings (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
";

/// A game has at most one active transfer.
const V2: &str = "
CREATE UNIQUE INDEX transfer_jobs_one_active ON transfer_jobs(game_id)
    WHERE game_id IS NOT NULL AND state IN ('Queued', 'Running', 'Paused');
";

/// The process of a running session, so a restart can tell whether it is still alive.
const V3: &str = "
ALTER TABLE play_sessions ADD COLUMN pid INTEGER;
ALTER TABLE play_sessions ADD COLUMN process_started INTEGER;
";

/// What extensions provide, why packages didn't load, and what the player trusts.
const V4: &str = "
ALTER TABLE extensions ADD COLUMN provides TEXT NOT NULL DEFAULT '[]';
ALTER TABLE extensions ADD COLUMN permissions TEXT NOT NULL DEFAULT '[]';

CREATE TABLE extension_errors (
    folder       TEXT PRIMARY KEY,
    extension_id TEXT,
    message      TEXT NOT NULL,
    recorded_at  TEXT NOT NULL
);

CREATE TABLE extension_approvals (
    id            TEXT NOT NULL,
    version       TEXT NOT NULL,
    digest        TEXT NOT NULL,
    publisher_key TEXT NOT NULL,
    approved_at   TEXT NOT NULL,
    PRIMARY KEY (id, version)
);

CREATE TABLE trusted_publishers (
    key      TEXT PRIMARY KEY,
    name     TEXT NOT NULL,
    added_at TEXT NOT NULL
);
";

/// Names, sizes and set-aside copies in the save history.
const V5: &str = "
ALTER TABLE save_lineage ADD COLUMN label TEXT;
ALTER TABLE save_lineage ADD COLUMN size_bytes INTEGER;
ALTER TABLE save_lineage ADD COLUMN conflict INTEGER NOT NULL DEFAULT 0;
UPDATE save_lineage SET conflict = 1 WHERE note = 'conflict copy';
";

/// The stretches of a session in which the game ran; suspended time is in none of them.
/// Sessions already counted get one, and so do open ones, which would otherwise count
/// nothing; abandoned ones stay uncounted.
const V6: &str = "
CREATE TABLE play_intervals (
    session_id TEXT NOT NULL REFERENCES play_sessions(id) ON DELETE CASCADE,
    started_at TEXT NOT NULL,
    ended_at   TEXT
);
CREATE INDEX play_intervals_session ON play_intervals(session_id);
CREATE UNIQUE INDEX play_intervals_open ON play_intervals(session_id) WHERE ended_at IS NULL;
INSERT INTO play_intervals (session_id, started_at, ended_at)
    SELECT id, started_at, ended_at FROM play_sessions
    WHERE ended_at IS NULL OR ended_at <> started_at;
";

pub(crate) fn migrate(conn: &mut Connection) -> Result<()> {
    apply(conn, MIGRATIONS)
}

/// Applies the pending migrations in one transaction: all of them, or none. The version is
/// read under the write lock, so two processes opening together don't both migrate.
fn apply(conn: &mut Connection, migrations: &[&str]) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let pending = usize::try_from(found)
        .ok()
        .and_then(|applied| migrations.get(applied..))
        .ok_or(StoreError::UnsupportedSchema {
            found,
            supported: migrations.len(),
        })?;

    if !pending.is_empty() {
        for sql in pending {
            tx.execute_batch(sql)?;
        }
        tx.pragma_update(None, "user_version", migrations.len() as i64)?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(conn: &Connection) -> i64 {
        conn.query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap()
    }

    fn tables(conn: &Connection) -> Vec<String> {
        let mut statement = conn
            .prepare(
                "SELECT name FROM sqlite_master
                 WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
            )
            .unwrap();
        let rows = statement.query_map([], |row| row.get(0)).unwrap();
        rows.collect::<rusqlite::Result<_>>().unwrap()
    }

    #[test]
    fn creates_the_schema_once() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        migrate(&mut conn).unwrap();

        assert_eq!(version(&conn), MIGRATIONS.len() as i64);
        assert_eq!(
            tables(&conn),
            [
                "extension_approvals",
                "extension_errors",
                "extensions",
                "games",
                "play_intervals",
                "play_sessions",
                "playtime_totals",
                "save_lineage",
                "settings",
                "transfer_jobs",
                "trusted_publishers",
            ]
        );
    }

    #[test]
    fn upgrading_from_version_3_keeps_extensions() {
        let mut conn = Connection::open_in_memory().unwrap();
        apply(&mut conn, &MIGRATIONS[..3]).unwrap();
        conn.execute(
            "INSERT INTO extensions VALUES ('a', '1', 'Preset', 'A', 1, 0, 'f', 's', NULL, 't')",
            [],
        )
        .unwrap();

        migrate(&mut conn).unwrap();

        let row: (String, String, String) = conn
            .query_row(
                "SELECT id, provides, permissions FROM extensions",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(row, ("a".into(), "[]".into(), "[]".into()));
        assert_eq!(version(&conn), 6);
    }

    #[test]
    fn upgrading_from_version_4_flags_the_conflict_copies() {
        let mut conn = Connection::open_in_memory().unwrap();
        apply(&mut conn, &MIGRATIONS[..4]).unwrap();
        conn.execute_batch(
            "INSERT INTO games VALUES ('g', 'c', 't', 's', NULL, NULL, NULL, NULL, '{}', 't', 't');
             INSERT INTO save_lineage (game_id, provider, save_id, saved_at, recorded_at, note)
             VALUES ('g', 'local', 'a', 't', 't', 'conflict copy'),
                    ('g', 'local', 'b', 't', 't', 'restored'),
                    ('g', 'local', 'c', 't', 't', NULL);",
        )
        .unwrap();

        migrate(&mut conn).unwrap();

        let flags: Vec<(bool, Option<i64>, Option<String>)> = conn
            .prepare("SELECT conflict, size_bytes, label FROM save_lineage ORDER BY seq")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            flags,
            [(true, None, None), (false, None, None), (false, None, None)]
        );
    }

    #[test]
    fn upgrading_from_version_5_keeps_what_sessions_counted() {
        let mut conn = Connection::open_in_memory().unwrap();
        apply(&mut conn, &MIGRATIONS[..5]).unwrap();
        conn.execute_batch(
            "INSERT INTO games VALUES ('g', 'c', 't', 's', NULL, NULL, NULL, NULL, '{}', 't', 't');
             INSERT INTO play_sessions (id, game_id, device_id, started_at, ended_at)
             VALUES ('counted', 'g', 'pc', 'a', 'b'), ('abandoned', 'g', 'pc', 'c', 'c'),
                    ('open', 'g', 'pc', 'd', NULL);",
        )
        .unwrap();

        migrate(&mut conn).unwrap();

        let intervals: Vec<(String, String, Option<String>)> = conn
            .prepare("SELECT * FROM play_intervals ORDER BY started_at")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            intervals,
            [
                ("counted".into(), "a".into(), Some("b".into())),
                ("open".into(), "d".into(), None)
            ]
        );
    }

    #[test]
    fn upgrades_only_what_is_pending() {
        let mut conn = Connection::open_in_memory().unwrap();
        apply(&mut conn, &["CREATE TABLE a (x)"]).unwrap();
        apply(&mut conn, &["CREATE TABLE a (x)", "CREATE TABLE b (x)"]).unwrap();

        assert_eq!(version(&conn), 2);
        assert_eq!(tables(&conn), ["a", "b"]);
    }

    #[test]
    fn a_failing_migration_changes_nothing() {
        let mut conn = Connection::open_in_memory().unwrap();

        assert!(apply(&mut conn, &["CREATE TABLE a (x)", "NOT SQL"]).is_err());
        assert_eq!(version(&conn), 0);
        assert!(tables(&conn).is_empty());
    }

    #[test]
    fn refuses_a_newer_database() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", 99).unwrap();

        let error = migrate(&mut conn).unwrap_err();
        assert!(matches!(
            error,
            StoreError::UnsupportedSchema { found: 99, .. }
        ));
    }
}
