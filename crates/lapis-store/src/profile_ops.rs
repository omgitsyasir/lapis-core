//! The `configProfile` ops of a game's profiles (`protocol/v1/lapis-sync.md` §3.5), inside the
//! caller's transaction.

use std::collections::BTreeMap;

use lapis_domain::{ConfigProfile, OpChange, OpKind, ProfileBlobs, profile_op_value};
use rusqlite::{OptionalExtension, Transaction};
use uuid::Uuid;

use crate::op_log::append_local_in;
use crate::save_ops::{latest_by_entity_in, latest_value_in};
use crate::{Result, Store};

/// Appends a `configProfile` op for each profile of the game whose newest op differs from what
/// it is now, and a `""` tombstone for each profile an op still holds for the game that is no
/// longer in its record. Returns how many ops were appended. A game that is not there has no
/// profiles.
pub(crate) fn profile_ops_in(
    tx: &Transaction<'_>,
    game_id: Uuid,
    blobs: &ProfileBlobs,
) -> Result<u32> {
    let document: Option<Option<String>> = tx
        .query_row(
            "SELECT json_extract(document, '$.configProfiles') FROM game_records WHERE id = ?1",
            [game_id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let profiles: Vec<ConfigProfile> = match document.flatten() {
        Some(text) => serde_json::from_str(&text)?,
        None => Vec::new(),
    };
    let none = BTreeMap::new();
    let mut appended = 0;
    for profile in &profiles {
        let entity = profile.id.to_string();
        let value = profile_op_value(game_id, profile, blobs.get(&profile.id).unwrap_or(&none));
        if latest_value_in(tx, OpKind::ConfigProfile, &entity)? != Some(Some(value.clone())) {
            append_local_in(tx, OpKind::ConfigProfile, &entity, "", OpChange::Set(value))?;
            appended += 1;
        }
    }
    let game = game_id.to_string();
    for (entity, latest) in latest_by_entity_in(tx, OpKind::ConfigProfile)? {
        let ours = latest.is_some_and(|v| v["gameId"] == game.as_str());
        if ours && !profiles.iter().any(|p| p.id.to_string() == entity) {
            append_local_in(tx, OpKind::ConfigProfile, &entity, "", OpChange::Tombstone)?;
            appended += 1;
        }
    }
    Ok(appended)
}

impl Store {
    /// Appends the `configProfile` ops that bring the log in step with the game's profiles,
    /// with `blobs` as the stored copies of their files. Returns how many were appended.
    pub fn note_config_profiles(&self, game_id: Uuid, blobs: &ProfileBlobs) -> Result<u32> {
        self.write(|tx| profile_ops_in(tx, game_id, blobs))
    }
}

#[cfg(test)]
#[path = "profile_ops_tests.rs"]
mod tests;
