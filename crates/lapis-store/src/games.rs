//! The game store calls. A game is a `game_records` row plus a `device_installs` row; see
//! `game_rows` for how they are written and read.

use std::collections::HashMap;

use chrono::Utc;
use lapis_domain::{CanonicalId, GameEntity, GameState, PlaytimeLedger};
use rusqlite::{Transaction, params};
use uuid::Uuid;

use crate::action_marks::apply_marks_in;
use crate::alias_view::{AliasView, shown_in};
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

    /// The game as this device shows it: the id of a hidden alias gives the record shown for
    /// its group, with the group's playtime folded in and its other records in `aliases`.
    pub fn game(&self, id: Uuid) -> Result<Option<GameEntity>> {
        self.read(|tx| shown_game_in(tx, id))
    }

    pub fn game_by_canonical_id(&self, canonical_id: &CanonicalId) -> Result<Option<GameEntity>> {
        self.read(|tx| {
            let raw = game_in(
                tx,
                "WHERE r.canonical_id = ?1 ORDER BY r.id",
                &canonical_id.to_string(),
            )?;
            match raw {
                Some(raw) => shown_game_in(tx, raw.id),
                None => Ok(None),
            }
        })
    }

    /// Every game, by title. Capabilities are left for the caller to compute.
    pub fn games(&self) -> Result<Vec<GameEntity>> {
        self.read(|tx| {
            let mut ledgers: HashMap<Uuid, PlaytimeLedger> = load_ledgers(tx, None)?;
            let mut statement =
                tx.prepare(&format!("{SELECT} ORDER BY r.title COLLATE NOCASE, r.id"))?;
            let rows = statement.query_and_then([], read_game)?;
            let games: Result<Vec<GameEntity>> = rows
                .map(|game| {
                    let mut game = game?;
                    apply_marks_in(tx, &mut game)?;
                    game.playtime = ledgers.remove(&game.id).unwrap_or_default();
                    Ok(game)
                })
                .collect();
            Ok(AliasView::load(tx)?.fold(games?))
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
}

/// The game `id` stands for on this device, folded with the rest of its group.
fn shown_game_in(tx: &Transaction<'_>, id: Uuid) -> Result<Option<GameEntity>> {
    let view = AliasView::load(tx)?;
    let group = view.group(id);
    if group.len() < 2 {
        return game_in(tx, "WHERE r.id = ?1", &id.to_string());
    }
    let mut members = Vec::new();
    for member in &group {
        members.extend(game_in(tx, "WHERE r.id = ?1", &member.to_string())?);
    }
    let shown = shown_in(tx, &view, id)?;
    let folded = view.fold(members);
    let wanted = if folded.iter().any(|g| g.id == id) {
        id
    } else {
        shown
    };
    Ok(folded.into_iter().find(|g| g.id == wanted))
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
    apply_marks_in(tx, &mut game)?;
    game.playtime = load_ledgers(tx, Some(game.id))?
        .remove(&game.id)
        .unwrap_or_default();
    Ok(Some(game))
}

#[cfg(test)]
#[path = "games_tests.rs"]
mod tests;
