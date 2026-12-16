//! The ops each kind of write appends, all inside the caller's transaction. Playtime,
//! achievement and session ops are written only for this device's own rows: other devices'
//! rows arrive as their ops.

use lapis_domain::{
    AchievementDefinition, AchievementProgress, DevicePlaytime, OpChange, OpKind,
    achievement_entity, achievement_field, diff_fields, game_fields, playtime_entity,
    strip_cache_paths,
};
use rusqlite::{OptionalExtension, Transaction};
use serde_json::{Value, json};

use crate::op_clock::is_own_device;
use crate::op_log::append_local_in;
use crate::{Result, StoreError};

/// A stored or new record document as the JSON the ops are made from: parsed as a record, so
/// that a document written by an older build and a new one compare equal.
pub(crate) fn record_value(document: &str) -> Result<Value> {
    let raw: Value = serde_json::from_str(document)?;
    let typed = serde_json::from_value::<lapis_domain::GameRecord>(raw.clone())
        .ok()
        .and_then(|record| serde_json::to_value(record).ok());
    Ok(typed.unwrap_or(raw))
}

/// One op per field that differs between `old` and `new`; a record with no `old` also
/// appends its creation first.
pub(crate) fn record_ops_in(
    tx: &Transaction<'_>,
    id: &str,
    old: Option<&Value>,
    new: &Value,
) -> Result<()> {
    if old.is_none() {
        append_local_in(tx, OpKind::Game, id, "", OpChange::Set(json!({})))?;
    }
    let old_fields = old.map(game_fields);
    for (field, change) in diff_fields(old_fields.as_ref(), &game_fields(new)) {
        append_local_in(tx, OpKind::Game, id, &field, change)?;
    }
    Ok(())
}

pub(crate) fn game_tombstone_in(tx: &Transaction<'_>, id: &str) -> Result<()> {
    append_local_in(tx, OpKind::Game, id, "", OpChange::Tombstone)?;
    Ok(())
}

pub(crate) fn playtime_op_in(
    tx: &Transaction<'_>,
    game_id: &str,
    device: &str,
    total: &DevicePlaytime,
) -> Result<()> {
    if !is_own_device(tx, device)? {
        return Ok(());
    }
    let entity = playtime_entity(game_id, device);
    let value = serde_json::to_value(total)?;
    append_local_in(tx, OpKind::Playtime, &entity, "", OpChange::Set(value))?;
    Ok(())
}

/// The definitions as they are synced: without cached icon paths.
pub(crate) fn synced_definitions(definitions: &[AchievementDefinition]) -> Result<Value> {
    let mut definitions = definitions.to_vec();
    definitions
        .iter_mut()
        .for_each(AchievementDefinition::forget_local_icons);
    let mut value = serde_json::to_value(definitions)?;
    strip_cache_paths(&mut value);
    Ok(value)
}

pub(crate) fn definitions_op_in(
    tx: &Transaction<'_>,
    game_id: &str,
    definitions: &Value,
) -> Result<()> {
    let change = OpChange::Set(definitions.clone());
    append_local_in(tx, OpKind::AchievementDefinitions, game_id, "", change)?;
    Ok(())
}

pub(crate) fn achievement_op_in(
    tx: &Transaction<'_>,
    game_id: &str,
    api_name: &str,
    device: &str,
    progress: &AchievementProgress,
) -> Result<()> {
    if !is_own_device(tx, device)? {
        return Ok(());
    }
    let entity = achievement_entity(game_id, api_name);
    let value = serde_json::to_value(progress)?;
    let field = achievement_field(device);
    append_local_in(
        tx,
        OpKind::Achievement,
        &entity,
        &field,
        OpChange::Set(value),
    )?;
    Ok(())
}

/// Game, device, start, end, estimated and app id of a `play_sessions` row.
type SessionRow = (String, String, String, Option<String>, bool, Option<String>);

/// The op of an ended session of this device, from its closed intervals. A session with none
/// (abandoned) writes nothing.
pub(crate) fn session_op_in(tx: &Transaction<'_>, session_id: &str) -> Result<()> {
    let session: Option<SessionRow> = tx
        .query_row(
            "SELECT game_id, device_id, started_at, ended_at, estimated, app_id
             FROM play_sessions WHERE id = ?1",
            [session_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .optional()?;
    let Some((game, device, started, Some(ended), estimated, app_id)) = session else {
        return Ok(());
    };
    if !is_own_device(tx, &device)? {
        return Ok(());
    }
    let intervals: Vec<Value> = tx
        .prepare(
            "SELECT started_at, ended_at FROM play_intervals
             WHERE session_id = ?1 AND ended_at IS NOT NULL ORDER BY started_at",
        )?
        .query_and_then([session_id], |row| {
            Ok::<_, StoreError>(json!([row.get::<_, String>(0)?, row.get::<_, String>(1)?]))
        })?
        .collect::<Result<_>>()?;
    if intervals.is_empty() {
        return Ok(());
    }
    let value = json!({
        "gameId": game, "deviceId": device, "startedAt": started, "endedAt": ended,
        "estimated": estimated, "appId": app_id, "intervals": intervals,
    });
    append_local_in(tx, OpKind::Session, session_id, "", OpChange::Set(value))?;
    Ok(())
}

#[cfg(test)]
#[path = "op_emit_tests.rs"]
mod tests;
