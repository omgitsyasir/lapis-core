//! How a game is stored: its record in `game_records`, this device's install in
//! `device_installs`. Queried fields of the install are columns; on read they win over the
//! install document.

use std::path::PathBuf;

use chrono::Utc;
use lapis_domain::{DeviceInstall, GameEntity, GameRecord, GameState, assign_action_ids};
use rusqlite::{OptionalExtension, Row, Transaction, params};
use uuid::Uuid;

use crate::action_marks::{actions_of, keep_hidden_in, mark_written_in};
use crate::codec::{enum_from_text, enum_to_text, time_to_text, to_sql_int, uuid_from_text};
use crate::op_emit::{record_ops_in, record_value};
use crate::{Result, StoreError};

/// A game's record joined with its install row, when it has one.
pub(crate) const SELECT: &str = "SELECT r.id, r.document, i.state, i.state_detail,
        i.install_dir, i.install_size_bytes, i.tree_hash, i.document AS install_document
    FROM game_records r LEFT JOIN device_installs i ON i.game_id = r.id";

/// Writes `game` under `id`: the record and the install row, in the caller's transaction.
pub(crate) fn write_game_in(tx: &Transaction<'_>, game: &GameEntity, id: Uuid) -> Result<()> {
    let entity = GameEntity { id, ..game.clone() };
    let (mut record, install) = entity.split();
    let old_document: Option<String> = tx
        .query_row(
            "SELECT document FROM game_records WHERE id = ?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let old_actions = old_document.as_deref().map(actions_of).unwrap_or_default();
    keep_hidden_in(tx, id, &old_actions, &mut record.actions)?;
    assign_action_ids(&mut record.actions);
    let now = time_to_text(Utc::now());
    let new_document = serde_json::to_string(&record)?;

    tx.execute(
        "INSERT INTO game_records (id, canonical_id, title, document, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)
         ON CONFLICT(id) DO UPDATE SET
             canonical_id = excluded.canonical_id, title = excluded.title,
             document = excluded.document, updated_at = excluded.updated_at",
        params![
            id.to_string(),
            record.canonical_id.to_string(),
            record.title,
            new_document,
            now,
        ],
    )?;
    mark_written_in(tx, id, &old_actions, &record.actions)?;
    let old = old_document.as_deref().map(record_value).transpose()?;
    record_ops_in(
        tx,
        &id.to_string(),
        old.as_ref(),
        &record_value(&new_document)?,
    )?;

    let size = install
        .install_size_bytes
        .map(|s| to_sql_int("device_installs.install_size_bytes", s))
        .transpose()?;
    let install_dir = install
        .install_dir
        .as_ref()
        .map(|d| d.to_string_lossy().into_owned());
    tx.execute(
        "INSERT INTO device_installs (game_id, state, state_detail, install_dir,
             install_size_bytes, tree_hash, document, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(game_id) DO UPDATE SET
             state = excluded.state, state_detail = excluded.state_detail,
             install_dir = excluded.install_dir,
             install_size_bytes = excluded.install_size_bytes,
             tree_hash = excluded.tree_hash, document = excluded.document,
             updated_at = excluded.updated_at",
        params![
            id.to_string(),
            enum_to_text("device_installs.state", &install.state)?,
            install.state_detail,
            install_dir,
            size,
            install.tree_hash,
            serde_json::to_string(&install)?,
            now,
        ],
    )?;
    Ok(())
}

/// Makes sure the game has an install row (none means "not here": the default install),
/// so that a narrow write can update it. `NotFound` when there is no such record.
pub(crate) fn ensure_install_row(tx: &Transaction<'_>, id: Uuid) -> Result<()> {
    let default = enum_to_text("device_installs.state", &GameState::default())?;
    tx.execute(
        "INSERT OR IGNORE INTO device_installs (game_id, state, document, updated_at)
         SELECT id, ?2, '{}', ?3 FROM game_records WHERE id = ?1",
        params![id.to_string(), default, time_to_text(Utc::now())],
    )?;
    let found: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM game_records WHERE id = ?1)",
        [id.to_string()],
        |row| row.get(0),
    )?;
    if found {
        Ok(())
    } else {
        Err(StoreError::not_found("game", id))
    }
}

/// The id and stored state of the record with this id, else the one with this canonical id
/// (sorting first): two records may share a canonical id, and a write must reach its own.
pub(crate) fn find_record(
    tx: &Transaction<'_>,
    canonical_id: &str,
    id: Uuid,
) -> Result<Option<(Uuid, GameState)>> {
    let found: Option<(String, Option<String>)> = tx
        .query_row(
            "SELECT r.id, i.state FROM game_records r
                 LEFT JOIN device_installs i ON i.game_id = r.id
             WHERE r.canonical_id = ?1 OR r.id = ?2
             ORDER BY r.id = ?2 DESC, r.canonical_id = ?1 DESC, r.id LIMIT 1",
            params![canonical_id, id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;

    found
        .map(|(id, state)| {
            let state = match state {
                Some(state) => enum_from_text("device_installs.state", &state)?,
                None => GameState::default(),
            };
            Ok((uuid_from_text("game_records.id", &id)?, state))
        })
        .transpose()
}

/// A row of [`SELECT`] as the entity (without playtime).
pub(crate) fn read_game(row: &Row<'_>) -> Result<GameEntity> {
    let mut record: GameRecord = serde_json::from_str(&row.get::<_, String>("document")?)?;
    record.id = uuid_from_text("game_records.id", &row.get::<_, String>("id")?)?;

    let mut install: DeviceInstall = match row.get::<_, Option<String>>("install_document")? {
        Some(document) => serde_json::from_str(&document)?,
        None => DeviceInstall::default(),
    };
    if let Some(state) = row.get::<_, Option<String>>("state")? {
        install.state = enum_from_text("device_installs.state", &state)?;
        install.state_detail = row.get("state_detail")?;
        install.install_dir = row
            .get::<_, Option<String>>("install_dir")?
            .map(PathBuf::from);
        install.install_size_bytes = row
            .get::<_, Option<i64>>("install_size_bytes")?
            .map(|size| {
                u64::try_from(size)
                    .map_err(|_| StoreError::corrupt("device_installs.install_size_bytes", size))
            })
            .transpose()?;
        install.tree_hash = row.get("tree_hash")?;
    }

    let mut game = GameEntity::join(record, install);
    // Records from before actions had ids.
    assign_action_ids(&mut game.actions);
    Ok(game)
}
