//! Applying received playtime, achievements, definitions and sessions (`protocol/v1/lapis-sync.md`
//! §3.2 to §3.4). None of it appends an op: the values are already in the log. Each needs the
//! game's record here and waits for it otherwise.

use lapis_domain::{
    AchievementDefinition, AchievementProgress, DevicePlaytime, OpKind, PlaytimeLedger, SyncOp,
};
use rusqlite::Transaction;
use uuid::Uuid;

use crate::achievements::{definitions_in, merge_progress_in, replace_definitions_in};
use crate::merge_game::is_stored;
use crate::merge_lww::{candidates_in, winner};
use crate::merge_sessions::{SessionValue, apply_session_in};
use crate::op_emit::synced_definitions;
use crate::playtime_rows::merge_rows_in;
use crate::{Result, StoreError};

/// What applying one thing came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Applied; `changed` when a stored row did.
    Done { changed: bool },
    /// The record it belongs to is not stored here.
    Waiting,
}

fn value_of<T: serde::de::DeserializeOwned>(op: &SyncOp) -> Result<T> {
    let value = op.value.clone().unwrap_or_default();
    Ok(serde_json::from_value(value)?)
}

/// Merges one device's playtime into its ledger row (max of counts, earliest first, latest last).
pub(crate) fn apply_playtime(tx: &Transaction<'_>, op: &SyncOp, game: Uuid) -> Result<Outcome> {
    if !is_stored(tx, &game.to_string())? {
        return Ok(Outcome::Waiting);
    }
    let total: DevicePlaytime = value_of(op)?;
    let mut ledger = PlaytimeLedger::default();
    ledger.devices.insert(op.device_id.clone(), total);
    let changed = merge_rows_in(tx, game, &ledger, false)?;
    Ok(Outcome::Done { changed })
}

/// Merges one device's progress on one achievement; unlocks need no definition.
pub(crate) fn apply_achievement(tx: &Transaction<'_>, op: &SyncOp, game: Uuid) -> Result<Outcome> {
    let key = game.to_string();
    if !is_stored(tx, &key)? {
        return Ok(Outcome::Waiting);
    }
    let api_name = op
        .entity
        .split_once('/')
        .map_or("", |(_, api_name)| api_name);
    let progress: AchievementProgress = value_of(op)?;
    let changed = merge_progress_in(tx, &key, api_name, &op.device_id, &progress)?;
    Ok(Outcome::Done { changed })
}

/// The newest definitions list, unless the local one says the same without its icon caches.
pub(crate) fn apply_definitions(tx: &Transaction<'_>, game: Uuid) -> Result<Outcome> {
    let key = game.to_string();
    if !is_stored(tx, &key)? {
        return Ok(Outcome::Waiting);
    }
    let candidates = candidates_in(tx, OpKind::AchievementDefinitions, &key)?;
    let Some(value) = winner(&candidates).and_then(|c| c.value()) else {
        return Ok(Outcome::Done { changed: false });
    };
    let wanted: Vec<AchievementDefinition> = serde_json::from_value(value.clone())?;
    let local = definitions_in(tx, &key)?;
    if synced_definitions(&local)? == synced_definitions(&wanted)? {
        return Ok(Outcome::Done { changed: false });
    }
    replace_definitions_in(tx, &key, &wanted)?;
    Ok(Outcome::Done { changed: true })
}

/// The newest `session` op of the entity, stored as a played session of another device.
pub(crate) fn apply_session(tx: &Transaction<'_>, entity: &str) -> Result<Outcome> {
    let id = Uuid::parse_str(entity).map_err(|_| StoreError::corrupt("sync_ops.entity", entity))?;
    let candidates = candidates_in(tx, OpKind::Session, entity)?;
    let Some(value) = winner(&candidates).and_then(|c| c.value()) else {
        return Ok(Outcome::Done { changed: false });
    };
    let session: SessionValue = serde_json::from_value(value.clone())?;
    if !is_stored(tx, &session.game_id.to_string())? {
        return Ok(Outcome::Waiting);
    }
    let changed = apply_session_in(tx, id, &session)?;
    Ok(Outcome::Done { changed })
}
