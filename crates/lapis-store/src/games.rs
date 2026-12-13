//! The `games` table. Queried fields are columns; the rest of the entity is a JSON document.
//! On read the columns win over the document.

use std::collections::HashMap;

use chrono::Utc;
use lapis_domain::{
    CanonicalId, EffectiveDetails, GameCapabilities, GameEntity, GameState, PlaytimeLedger,
    assign_action_ids,
};
use rusqlite::{OptionalExtension, Row, Transaction, params};
use uuid::Uuid;

use crate::codec::{enum_from_text, enum_to_text, time_to_text, to_sql_int, uuid_from_text};
use crate::sessions::{load_ledgers, merge_ledger};
use crate::{Result, Store, StoreError};

const SELECT: &str = "SELECT id, state, state_detail, document FROM games";

impl Store {
    /// Inserts the game, or replaces the record that has its canonical id (else its id).
    /// An existing record keeps its id, which is returned; playtime is merged, never lowered.
    /// The stored state must be allowed to move to the entity's.
    pub fn upsert_game(&self, game: &GameEntity) -> Result<Uuid> {
        self.write(|tx| upsert_game_in(tx, game))
    }

    pub fn game(&self, id: Uuid) -> Result<Option<GameEntity>> {
        self.one_game("WHERE id = ?1", &id.to_string())
    }

    pub fn game_by_canonical_id(&self, canonical_id: &CanonicalId) -> Result<Option<GameEntity>> {
        self.one_game("WHERE canonical_id = ?1", &canonical_id.to_string())
    }

    /// Every game, by title. Capabilities are left for the caller to compute.
    pub fn games(&self) -> Result<Vec<GameEntity>> {
        self.read(|tx| {
            let mut ledgers: HashMap<Uuid, PlaytimeLedger> = load_ledgers(tx, None)?;
            let mut statement =
                tx.prepare(&format!("{SELECT} ORDER BY title COLLATE NOCASE, id"))?;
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
        let name = enum_to_text("games.state", &to)?;

        self.write(|tx| {
            let from: String = tx
                .query_row(
                    "SELECT state FROM games WHERE id = ?1",
                    [id.to_string()],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or_else(|| StoreError::not_found("game", id))?;
            enum_from_text::<GameState>("games.state", &from)?.transition(to)?;
            tx.execute(
                "UPDATE games SET state = ?2, state_detail = ?3, updated_at = ?4 WHERE id = ?1",
                params![id.to_string(), name, detail, time_to_text(Utc::now())],
            )?;
            Ok(())
        })
    }

    /// Deletes the game with its sessions, playtime and save lineage; its transfer jobs stay.
    pub fn delete_game(&self, id: Uuid) -> Result<bool> {
        self.write(|tx| Ok(tx.execute("DELETE FROM games WHERE id = ?1", [id.to_string()])? > 0))
    }

    fn one_game(&self, filter: &str, value: &str) -> Result<Option<GameEntity>> {
        self.read(|tx| game_in(tx, filter, value))
    }
}

/// [`Store::upsert_game`] inside a caller's write transaction.
pub(crate) fn upsert_game_in(tx: &Transaction<'_>, game: &GameEntity) -> Result<Uuid> {
    let state = enum_to_text("games.state", &game.state)?;
    let size = game
        .install_size_bytes
        .map(|s| to_sql_int("games.install_size_bytes", s))
        .transpose()?;
    let install_dir = game
        .install_dir
        .as_ref()
        .map(|d| d.to_string_lossy().into_owned());
    let canonical_id = game.canonical_id.to_string();

    let existing = find_record(tx, &canonical_id, game.id)?;
    let id = match existing {
        Some((id, from)) => {
            from.transition(game.state)?;
            id
        }
        None => game.id,
    };
    let mut record = GameEntity {
        id,
        playtime: PlaytimeLedger::default(),
        capabilities: GameCapabilities::default(),
        effective: EffectiveDetails::default(),
        ..game.clone()
    };
    assign_action_ids(&mut record.actions);
    let document = serde_json::to_string(&record)?;

    tx.execute(
        "INSERT INTO games (id, canonical_id, title, state, state_detail, install_dir,
             install_size_bytes, tree_hash, document, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)
         ON CONFLICT(id) DO UPDATE SET
             canonical_id = excluded.canonical_id, title = excluded.title,
             state = excluded.state, state_detail = excluded.state_detail,
             install_dir = excluded.install_dir,
             install_size_bytes = excluded.install_size_bytes,
             tree_hash = excluded.tree_hash, document = excluded.document,
             updated_at = excluded.updated_at",
        params![
            id.to_string(),
            canonical_id,
            game.title,
            state,
            game.state_detail,
            install_dir,
            size,
            game.tree_hash,
            document,
            time_to_text(Utc::now()),
        ],
    )?;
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

fn find_record(
    tx: &Transaction<'_>,
    canonical_id: &str,
    id: Uuid,
) -> Result<Option<(Uuid, GameState)>> {
    // The canonical id match sorts first.
    let found: Option<(String, String)> = tx
        .query_row(
            "SELECT id, state FROM games WHERE canonical_id = ?1 OR id = ?2
             ORDER BY canonical_id = ?1 DESC LIMIT 1",
            params![canonical_id, id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;

    found
        .map(|(id, state)| {
            Ok((
                uuid_from_text("games.id", &id)?,
                enum_from_text("games.state", &state)?,
            ))
        })
        .transpose()
}

fn read_game(row: &Row<'_>) -> Result<GameEntity> {
    let mut game: GameEntity = serde_json::from_str(&row.get::<_, String>("document")?)?;
    game.id = uuid_from_text("games.id", &row.get::<_, String>("id")?)?;
    game.state = enum_from_text("games.state", &row.get::<_, String>("state")?)?;
    game.state_detail = row.get("state_detail")?;
    // Records from before actions had ids.
    assign_action_ids(&mut game.actions);
    Ok(game)
}

#[cfg(test)]
#[path = "games_tests.rs"]
mod tests;
