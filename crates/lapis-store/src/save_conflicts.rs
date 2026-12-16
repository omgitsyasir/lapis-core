//! Reading the save state a merge decided: conflicts between devices' histories, and what the
//! heads add up to now (`protocol/v1/lapis-sync.md` §3.6).

use chrono::{DateTime, Utc};
use lapis_domain::{HeadsOutcome, OpKind};
use rusqlite::params;
use uuid::Uuid;

use crate::codec::{time_from_text, uuid_from_text};
use crate::merge_lww::op_from;
use crate::merge_report::MergeReport;
use crate::merge_saves::{outcome_in, settle_game_in, valid};
use crate::{Result, Store};

/// Two or more save histories that diverged: none contains the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveConflict {
    /// `sc_` and 32 hex digits, the same on every device for the same heads.
    pub id: String,
    pub game_id: Uuid,
    /// The head nodes, sorted.
    pub heads: Vec<String>,
    pub detected_at: DateTime<Utc>,
}

impl Store {
    /// The open save conflicts of `game`, or of every game, by detection time.
    pub fn save_conflicts(&self, game: Option<Uuid>) -> Result<Vec<SaveConflict>> {
        self.read(|tx| {
            let mut statement = tx.prepare(
                "SELECT id, game_id, heads, detected_at FROM save_conflicts
                 WHERE ?1 IS NULL OR game_id = ?1 ORDER BY detected_at, id",
            )?;
            let rows = statement.query_map(params![game.map(|g| g.to_string())], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?;
            let mut found = Vec::new();
            for row in rows {
                let (id, game_id, heads, detected_at) = row?;
                found.push(SaveConflict {
                    id,
                    game_id: uuid_from_text("save_conflicts.game_id", &game_id)?,
                    heads: serde_json::from_str(&heads)?,
                    detected_at: time_from_text("save_conflicts.detected_at", &detected_at)?,
                });
            }
            Ok(found)
        })
    }

    /// What the newest head of every device adds up to for `game`, computed from the op log.
    pub fn save_merge_state(&self, game: Uuid) -> Result<HeadsOutcome> {
        self.read(|tx| outcome_in(tx, game))
    }

    /// Recomputes the save state of `game`, as after a local save moved this device's head:
    /// records or clears its conflict and reports a fast-forward when another device is ahead.
    pub fn refresh_save_state(&self, game: Uuid) -> Result<MergeReport> {
        self.write(|tx| {
            let mut report = MergeReport::default();
            let mut statement = tx.prepare(
                "SELECT seq, op FROM sync_ops WHERE applied = 0 AND kind = ?1
                 AND entity LIKE ?2 || '/%'",
            )?;
            let rows = statement.query_map(
                params![OpKind::SaveHead.as_str(), game.to_string()],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
            )?;
            let mut pending = Vec::new();
            for row in rows {
                let (seq, text) = row?;
                if valid(&op_from(&text)?) {
                    pending.push(seq);
                }
            }
            settle_game_in(tx, game, &pending, &mut report)?;
            Ok(report)
        })
    }
}
