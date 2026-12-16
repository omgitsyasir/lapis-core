//! Freezing and thawing a running game's record: its state and the intervals its open
//! sessions are counted by move together.

use chrono::{DateTime, Utc};
use lapis_domain::GameState;
use rusqlite::{Transaction, params};
use uuid::Uuid;

use crate::codec::{enum_to_text, time_to_text};
use crate::{Result, Store};

impl Store {
    /// Moves a `Running` game to `Suspended` and stops counting its open sessions at `at`.
    /// False, changing nothing, in any other state.
    pub fn suspend_running(&self, game_id: Uuid, at: DateTime<Utc>) -> Result<bool> {
        self.write(|tx| {
            if !move_state(tx, game_id, GameState::Running, GameState::Suspended, at)? {
                return Ok(false);
            }
            tx.execute(
                "UPDATE play_intervals SET ended_at = ?2
                 WHERE ended_at IS NULL AND session_id IN
                     (SELECT id FROM play_sessions WHERE game_id = ?1 AND ended_at IS NULL)",
                params![game_id.to_string(), time_to_text(at)],
            )?;
            Ok(true)
        })
    }

    /// Moves a `Suspended` game back to `Running` and counts its open sessions again from
    /// `at`. False, changing nothing, in any other state.
    pub fn resume_suspended(&self, game_id: Uuid, at: DateTime<Utc>) -> Result<bool> {
        self.write(|tx| {
            if !move_state(tx, game_id, GameState::Suspended, GameState::Running, at)? {
                return Ok(false);
            }
            tx.execute(
                "INSERT INTO play_intervals (session_id, started_at)
                 SELECT id, ?2 FROM play_sessions
                 WHERE game_id = ?1 AND ended_at IS NULL AND id NOT IN
                     (SELECT session_id FROM play_intervals WHERE ended_at IS NULL)",
                params![game_id.to_string(), time_to_text(at)],
            )?;
            Ok(true)
        })
    }
}

/// False when the game isn't in `from`.
fn move_state(
    tx: &Transaction<'_>,
    game_id: Uuid,
    from: GameState,
    to: GameState,
    at: DateTime<Utc>,
) -> Result<bool> {
    let changed = tx.execute(
        "UPDATE device_installs SET state = ?3, state_detail = NULL, updated_at = ?4
         WHERE game_id = ?1 AND state = ?2",
        params![
            game_id.to_string(),
            enum_to_text("device_installs.state", &from)?,
            enum_to_text("device_installs.state", &to)?,
            time_to_text(at)
        ],
    )?;
    Ok(changed > 0)
}

#[cfg(test)]
#[path = "suspend_tests.rs"]
mod tests;
