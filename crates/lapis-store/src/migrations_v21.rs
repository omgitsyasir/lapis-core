//! Schema version 21: what sync passes and the action decision need (`protocol/v1/lapis-sync.md`
//! §5, §8). Ops remember the instance they came through, each instance has its own push
//! position, and this device keeps which launch actions it accepted or rejected.

use lapis_domain::{LaunchAction, action_fingerprint, assign_action_ids};
use rusqlite::{Transaction, params};
use serde_json::Value;

use crate::codec::time_to_text;
use crate::{Result, StoreError};

const TABLES: &str = "
ALTER TABLE sync_ops ADD COLUMN remote_id TEXT;
CREATE INDEX sync_ops_remote ON sync_ops(remote_id, device_id);

CREATE TABLE sync_remote_state (
    remote_id   TEXT PRIMARY KEY,
    pushed_seq  INTEGER NOT NULL DEFAULT 0,
    cursor      TEXT,
    last_ok_at  TEXT,
    last_error  TEXT
);

-- Device only, never synced.
CREATE TABLE action_marks (
    game_id     TEXT NOT NULL REFERENCES game_records(id) ON DELETE CASCADE,
    fingerprint TEXT NOT NULL,
    action_id   TEXT NOT NULL,
    mark        TEXT NOT NULL CHECK (mark IN ('accepted', 'rejected')),
    marked_at   TEXT NOT NULL,
    PRIMARY KEY (game_id, fingerprint)
);
";

/// Adds the tables, then accepts every action of every record this device holds: all of it
/// existed here before sync did.
pub(crate) fn v21(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(TABLES)?;
    let rows: Vec<(String, String)> = tx
        .prepare(
            "SELECT r.id, r.document FROM game_records r
             JOIN device_installs i ON i.game_id = r.id",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let now = time_to_text(chrono::Utc::now());
    for (id, document) in rows {
        let document: Value = serde_json::from_str(&document)?;
        let Some(actions) = document.get("actions") else {
            continue;
        };
        let mut actions: Vec<LaunchAction> = serde_json::from_value(actions.clone())
            .map_err(|_| StoreError::corrupt("game_records.document", &id))?;
        assign_action_ids(&mut actions);
        for action in &actions {
            tx.execute(
                "INSERT OR IGNORE INTO action_marks
                     (game_id, fingerprint, action_id, mark, marked_at)
                 VALUES (?1, ?2, ?3, 'accepted', ?4)",
                params![id, action_fingerprint(action), action.id, now],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "migrations_v21_tests.rs"]
mod tests;
