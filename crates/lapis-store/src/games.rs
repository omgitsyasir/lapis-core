//! The game store calls. A game is a `game_records` row plus a `device_installs` row; see
//! `game_rows` for how they are written and read.

use std::collections::HashMap;

use chrono::Utc;
use lapis_domain::{CanonicalId, GameEntity, GameState, PlaytimeLedger};
use rusqlite::{Transaction, params};
use uuid::Uuid;

use crate::codec::{enum_from_text, enum_to_text, time_to_text};
use crate::game_rows::{SELECT, ensure_install_row, find_record, read_game, write_game_in};
use crate::merge_lww::unapply_dependents_in;
use crate::op_emit::game_tombstone_in;
use crate::playtime_rows::{load_ledgers, merge_ledger};
use crate::{Result, Store};

impl Store {
    /// Inserts the game, or replaces the record that has its canonical id (else its id).
    /// An existing record keeps its id, which is returned; playtime is merged, never lowered.
    /// The stored state must be allowed to move to the entity's.
    pub fn upsert_game(&self, game: &GameEntity) -> Result<Uuid> {
        self.write(|tx| upsert_game_in(tx, game))
    }

    pub fn game(&self, id: Uuid) -> Result<Option<GameEntity>> {
        self.one_game("WHERE r.id = ?1", &id.to_string())
    }

    pub fn game_by_canonical_id(&self, canonical_id: &CanonicalId) -> Result<Option<GameEntity>> {
        self.one_game(
            "WHERE r.canonical_id = ?1 ORDER BY r.id",
            &canonical_id.to_string(),
        )
    }

    /// Every game, by title. Capabilities are left for the caller to compute.
    pub fn games(&self) -> Result<Vec<GameEntity>> {
        self.read(|tx| {
            let mut ledgers: HashMap<Uuid, PlaytimeLedger> = load_ledgers(tx, None)?;
            let mut statement =
                tx.prepare(&format!("{SELECT} ORDER BY r.title COLLATE NOCASE, r.id"))?;
            let rows = statement.query_and_then([], read_game)?;
            rows.map(|game| {
                let mut game = game?;
                game.playtime = ledgers.remove(&game.id).unwrap_or_default();
                Ok(game)
            })
            .collect()
        })
    }

    /// Moves a game to another state, checking the transition against the stored one.
    pub fn set_game_state(&self, id: Uuid, to: GameState, detail: Option<&str>) -> Result<()> {
        let name = enum_to_text("device_installs.state", &to)?;

        self.write(|tx| {
            ensure_install_row(tx, id)?;
            let from: String = tx.query_row(
                "SELECT state FROM device_installs WHERE game_id = ?1",
                [id.to_string()],
                |row| row.get(0),
            )?;
            enum_from_text::<GameState>("device_installs.state", &from)?.transition(to)?;
            tx.execute(
                "UPDATE device_installs SET state = ?2, state_detail = ?3, updated_at = ?4
                 WHERE game_id = ?1",
                params![id.to_string(), name, detail, time_to_text(Utc::now())],
            )?;
            Ok(())
        })
    }

    /// Deletes the game with its sessions, playtime and save lineage; its transfer jobs stay.
    pub fn delete_game(&self, id: Uuid) -> Result<bool> {
        self.write(|tx| {
            let key = id.to_string();
            let deleted = tx.execute("DELETE FROM game_records WHERE id = ?1", [&key])?;
            if deleted > 0 {
                game_tombstone_in(tx, &key)?;
                unapply_dependents_in(tx, &key)?;
            }
            Ok(deleted > 0)
        })
    }

    fn one_game(&self, filter: &str, value: &str) -> Result<Option<GameEntity>> {
        self.read(|tx| game_in(tx, filter, value))
    }
}

/// [`Store::upsert_game`] inside a caller's write transaction.
pub(crate) fn upsert_game_in(tx: &Transaction<'_>, game: &GameEntity) -> Result<Uuid> {
    let id = match find_record(tx, &game.canonical_id.to_string(), game.id)? {
        Some((id, from)) => {
            from.transition(game.state)?;
            id
        }
        None => game.id,
    };
    write_game_in(tx, game, id)?;
    merge_ledger(tx, id, &game.playtime)?;
    Ok(id)
}

/// The one game matching `filter`, with its playtime.
pub(crate) fn game_in(
    tx: &Transaction<'_>,
    filter: &str,
    value: &str,
) -> Result<Option<GameEntity>> {
    let mut statement = tx.prepare(&format!("{SELECT} {filter}"))?;
    let game = statement
        .query_and_then([value], read_game)?
        .next()
        .transpose()?;
    let Some(mut game) = game else {
        return Ok(None);
    };
    game.playtime = load_ledgers(tx, Some(game.id))?
        .remove(&game.id)
        .unwrap_or_default();
    Ok(Some(game))
}

#[cfg(test)]
#[path = "games_tests.rs"]
mod tests;
