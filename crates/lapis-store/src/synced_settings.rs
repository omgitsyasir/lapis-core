//! Settings maps kept as ops (`protocol/v1/lapis-sync.md` §3.8): a game's settings for an
//! extension and a host's settings. They have no table: the current map is the newest op of
//! each field among the ops of the entity, so a key this build doesn't understand survives
//! and travels on.

use std::collections::BTreeMap;

use lapis_domain::{
    OpError, OpKind, check_settings_entity, diff_settings, game_extension_settings_entity,
    setting_field, setting_key,
};
use rusqlite::Transaction;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::merge_game::is_stored;
use crate::merge_lww::{Candidate, candidates_in, winner};
use crate::op_log::append_local_in;
use crate::{Result, Store, StoreError};

/// The result of replacing a settings map.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsWrite {
    /// The whole map now.
    pub values: Map<String, Value>,
    /// Whether any op was written.
    pub changed: bool,
}

/// The newest candidate per field.
pub(crate) fn winners_of(candidates: &[Candidate]) -> BTreeMap<&str, &Candidate> {
    let mut by_field: BTreeMap<&str, Vec<&Candidate>> = BTreeMap::new();
    for candidate in candidates {
        by_field
            .entry(&candidate.field)
            .or_default()
            .push(candidate);
    }
    by_field
        .into_iter()
        .filter_map(|(field, group)| winner(group).map(|w| (field, w)))
        .collect()
}

/// The map of `entity`: every field whose newest op is a `Set`, keyed by its decoded name.
pub(crate) fn settings_view_in(
    tx: &Transaction<'_>,
    kind: OpKind,
    entity: &str,
) -> Result<Map<String, Value>> {
    let candidates = candidates_in(tx, kind, entity)?;
    let mut map = Map::new();
    for (field, candidate) in winners_of(&candidates) {
        if let (Some(key), Some(value)) = (setting_key(field), candidate.value()) {
            map.insert(key, value.clone());
        }
    }
    Ok(map)
}

/// Appends the ops that turn `old` into `new`; keys with no field (the empty key) are skipped.
/// Whether any op was written.
pub(crate) fn write_settings_in(
    tx: &Transaction<'_>,
    kind: OpKind,
    entity: &str,
    old: &Map<String, Value>,
    new: &Map<String, Value>,
) -> Result<bool> {
    let mut wrote = false;
    for (key, change) in diff_settings(old, new) {
        let Some(field) = setting_field(&key) else {
            continue;
        };
        append_local_in(tx, kind, entity, &field, change)?;
        wrote = true;
    }
    Ok(wrote)
}

fn entity_of(kind: OpKind, entity: &str) -> Result<()> {
    check_settings_entity(kind, entity).map_err(|reason| OpError::Invalid { reason }.into())
}

fn game_entity(game_id: Uuid, extension_id: &str) -> Result<String> {
    let entity = game_extension_settings_entity(&game_id.to_string(), extension_id);
    entity_of(OpKind::GameExtensionSettings, &entity)?;
    Ok(entity)
}

impl Store {
    /// The settings of game `game_id` for extension `extension_id` (any case): only the keys
    /// that are set. Merged keys this build doesn't know are included.
    pub fn game_extension_settings(
        &self,
        game_id: Uuid,
        extension_id: &str,
    ) -> Result<Map<String, Value>> {
        let entity = game_entity(game_id, extension_id)?;
        self.read(|tx| {
            if !is_stored(tx, &game_id.to_string())? {
                return Err(StoreError::not_found("game", game_id));
            }
            settings_view_in(tx, OpKind::GameExtensionSettings, &entity)
        })
    }

    /// Replaces the settings of a game for an extension: one op per added or changed key, a
    /// tombstone per removed key, nothing for an unchanged one. `{}` removes every key.
    pub fn set_game_extension_settings(
        &self,
        game_id: Uuid,
        extension_id: &str,
        values: &Map<String, Value>,
    ) -> Result<SettingsWrite> {
        let entity = game_entity(game_id, extension_id)?;
        self.write(|tx| {
            if !is_stored(tx, &game_id.to_string())? {
                return Err(StoreError::not_found("game", game_id));
            }
            let kind = OpKind::GameExtensionSettings;
            let old = settings_view_in(tx, kind, &entity)?;
            let changed = write_settings_in(tx, kind, &entity, &old, values)?;
            Ok(SettingsWrite {
                values: settings_view_in(tx, kind, &entity)?,
                changed,
            })
        })
    }

    /// The settings of `host`.
    pub fn host_settings(&self, host: &str) -> Result<Map<String, Value>> {
        entity_of(OpKind::HostSettings, host)?;
        self.read(|tx| settings_view_in(tx, OpKind::HostSettings, host))
    }

    /// Changes the settings of `host`: `None` removes a key, `Some` sets it (`null` is a
    /// value). Writes ops only for keys that change. The limits are the caller's to check.
    pub fn set_host_settings(
        &self,
        host: &str,
        changes: &BTreeMap<String, Option<Value>>,
    ) -> Result<SettingsWrite> {
        entity_of(OpKind::HostSettings, host)?;
        self.write(|tx| {
            let kind = OpKind::HostSettings;
            let old = settings_view_in(tx, kind, host)?;
            let mut new = old.clone();
            for (key, change) in changes {
                match change {
                    Some(value) => new.insert(key.clone(), value.clone()),
                    None => new.remove(key),
                };
            }
            let changed = write_settings_in(tx, kind, host, &old, &new)?;
            Ok(SettingsWrite {
                values: settings_view_in(tx, kind, host)?,
                changed,
            })
        })
    }
}

#[cfg(test)]
#[path = "synced_settings_tests.rs"]
mod tests;
