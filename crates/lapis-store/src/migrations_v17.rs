//! Schema version 17: a game splits into the synced `game_records` and the per-device
//! `device_installs` (`protocol/v1/lapis-sync.md` §1). Also the step type that lets a
//! migration be code as well as SQL.

use lapis_domain::split_document;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::Value;

use crate::{Result, StoreError};

/// One schema version: SQL, or code for what SQL can't do (rewriting JSON documents).
pub(crate) enum Step {
    Sql(&'static str),
    Code(fn(&Transaction<'_>) -> Result<()>),
}

/// Anything that can be one migration; lets tests apply plain SQL strings too.
pub(crate) trait Migration {
    fn run(&self, tx: &Transaction<'_>) -> Result<()>;
}

impl Migration for Step {
    fn run(&self, tx: &Transaction<'_>) -> Result<()> {
        match self {
            Step::Sql(sql) => Ok(tx.execute_batch(sql)?),
            Step::Code(code) => code(tx),
        }
    }
}

impl Migration for &str {
    fn run(&self, tx: &Transaction<'_>) -> Result<()> {
        Ok(tx.execute_batch(self)?)
    }
}

/// Applies the pending migrations in one transaction: all of them, or none. The version is
/// read under the write lock, so two processes opening together don't both migrate. Foreign
/// keys are off meanwhile (a table rebuild must not cascade into its children) and checked
/// before the commit; the setting is put back after.
pub(crate) fn apply<M: Migration>(conn: &mut Connection, migrations: &[M]) -> Result<()> {
    let keys: bool = conn.query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
    conn.pragma_update(None, "foreign_keys", false)?;
    let done = apply_in_transaction(conn, migrations);
    conn.pragma_update(None, "foreign_keys", keys)?;
    done
}

fn apply_in_transaction<M: Migration>(conn: &mut Connection, migrations: &[M]) -> Result<()> {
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
        for migration in pending {
            migration.run(&tx)?;
        }
        let broken: Option<String> = tx
            .query_row("PRAGMA foreign_key_check", [], |row| row.get(0))
            .optional()?;
        if let Some(table) = broken {
            return Err(StoreError::corrupt("foreign_key_check", table));
        }
        tx.pragma_update(None, "user_version", migrations.len() as i64)?;
    }
    tx.commit()?;
    Ok(())
}

const SPLIT_TABLES: &str = "
ALTER TABLE games RENAME TO game_records;

CREATE TABLE device_installs (
    game_id            TEXT PRIMARY KEY REFERENCES game_records(id) ON DELETE CASCADE,
    state              TEXT NOT NULL,
    state_detail       TEXT,
    install_dir        TEXT,
    install_size_bytes INTEGER,
    tree_hash          TEXT,
    document           TEXT NOT NULL,
    updated_at         TEXT NOT NULL
);

INSERT INTO device_installs (game_id, state, state_detail, install_dir, install_size_bytes,
                             tree_hash, document, updated_at)
SELECT id, state, state_detail, install_dir, install_size_bytes, tree_hash, '{}', updated_at
FROM game_records;
";

const DROP_COLUMNS: &str = "
ALTER TABLE game_records DROP COLUMN state;
ALTER TABLE game_records DROP COLUMN state_detail;
ALTER TABLE game_records DROP COLUMN install_dir;
ALTER TABLE game_records DROP COLUMN install_size_bytes;
ALTER TABLE game_records DROP COLUMN tree_hash;
";

/// Every `games` row becomes one record row and one install row for this device. Renaming
/// the table makes SQLite repoint every child table's `REFERENCES games(id)`.
pub(crate) fn split_games(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(SPLIT_TABLES)?;

    let rows: Vec<(String, String)> = tx
        .prepare("SELECT id, document FROM game_records")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, document) in rows {
        let Ok(Value::Object(document)) = serde_json::from_str(&document) else {
            return Err(StoreError::corrupt("games.document", id));
        };
        let (record, install) = split_document(document);
        tx.execute(
            "UPDATE game_records SET document = ?2 WHERE id = ?1",
            rusqlite::params![id, serde_json::to_string(&record)?],
        )?;
        tx.execute(
            "UPDATE device_installs SET document = ?2 WHERE game_id = ?1",
            rusqlite::params![id, serde_json::to_string(&install)?],
        )?;
    }

    tx.execute_batch(DROP_COLUMNS)?;
    Ok(())
}
