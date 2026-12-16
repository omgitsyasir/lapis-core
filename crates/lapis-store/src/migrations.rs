//! Schema versions, tracked in `PRAGMA user_version`. Never edit a shipped migration:
//! append a new one.

use rusqlite::{Connection, TransactionBehavior};

use crate::migrations_v15::V15;
use crate::migrations_v16::V16;
use crate::{Result, StoreError};

const MIGRATIONS: &[&str] = &[
    V1, V2, V3, V4, V5, V6, V7, V8, V9, V10, V11, V12, V13, V14, V15, V16,
];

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

/// When a session was last seen running and whether its end is a guess, and the engine's log,
/// whose entries outlive the games they are about.
const V7: &str = "
ALTER TABLE play_sessions ADD COLUMN last_seen TEXT;
ALTER TABLE play_sessions ADD COLUMN estimated INTEGER NOT NULL DEFAULT 0;
CREATE INDEX play_intervals_started ON play_intervals(started_at);
CREATE TABLE diagnostics (
    seq     INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id  TEXT NOT NULL,
    time    TEXT NOT NULL,
    level   INTEGER NOT NULL,
    source  TEXT NOT NULL,
    code    TEXT NOT NULL,
    message TEXT NOT NULL,
    game    TEXT
);
";

/// Uninstalls under way. A game with a row is left alone by everything else.
const V8: &str = "
CREATE TABLE uninstalls (
    game_id    TEXT PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
    document   TEXT NOT NULL,
    started_at TEXT NOT NULL
);
";

/// Achievement definitions, and each device's progress. Unlocks have no key to the
/// definitions: they may arrive first, and outlive a replaced list.
const V9: &str = "
CREATE TABLE achievements (
    game_id  TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    api_name TEXT NOT NULL,
    position INTEGER NOT NULL,
    document TEXT NOT NULL,
    PRIMARY KEY (game_id, api_name)
);
CREATE TABLE achievement_unlocks (
    game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    api_name    TEXT NOT NULL,
    device      TEXT NOT NULL,
    unlocked_at TEXT,
    \"current\"   INTEGER,
    \"max\"       INTEGER,
    PRIMARY KEY (game_id, api_name, device)
);
";

/// Where each extension stands with the player, and the releases that extensions came from.
const V10: &str = "
ALTER TABLE extensions ADD COLUMN approval TEXT NOT NULL DEFAULT 'needed';
UPDATE extensions SET approval = 'notRequired' WHERE is_executable = 0;
ALTER TABLE extensions ADD COLUMN problem TEXT;
CREATE TABLE extension_origins (
    id       TEXT PRIMARY KEY COLLATE NOCASE,
    document TEXT NOT NULL
);
";

/// Why a save state was pinned, like before an update.
const V11: &str = "
ALTER TABLE save_lineage ADD COLUMN reason TEXT;
";

/// Extensions no longer have approvals or trusted publishers: an enabled, sound one runs.
const V12: &str = "
DROP TABLE extension_approvals;
DROP TABLE trusted_publishers;
ALTER TABLE extensions DROP COLUMN approval;
ALTER TABLE extensions DROP COLUMN publisher_key;
";

/// Where each extension came from. Rows of kinds only manifest v1 had are dropped: the
/// package then reports `extension.unsupportedKind` on the next scan.
const V13: &str = "
ALTER TABLE extensions ADD COLUMN source TEXT NOT NULL DEFAULT 'file';
UPDATE extensions SET source = 'github'
    WHERE source_key LIKE 'github:%' OR id IN (SELECT id FROM extension_origins);
DELETE FROM extension_origins WHERE id IN (SELECT id FROM extensions
    WHERE kind IN ('Discover', 'ManifestSource', 'Preset', 'SaveSync'));
DELETE FROM extensions WHERE kind IN ('Discover', 'ManifestSource', 'Preset', 'SaveSync');
";

/// Each extension's config, as JSON validated against its manifest's `configSchema`, with
/// secrets already stripped. Kept when the extension is uninstalled, so a reinstall finds it.
const V14: &str = "
CREATE TABLE extension_configs (
    id         TEXT PRIMARY KEY COLLATE NOCASE,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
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
#[path = "migrations_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "migrations_v12_tests.rs"]
mod v12_tests;

#[cfg(test)]
#[path = "migrations_v13_tests.rs"]
mod v13_tests;

#[cfg(test)]
#[path = "migrations_v14_tests.rs"]
mod v14_tests;

#[cfg(test)]
#[path = "migrations_v15_tests.rs"]
mod v15_tests;

#[cfg(test)]
#[path = "migrations_v16_tests.rs"]
mod v16_tests;
