//! The `configProfile` ops of a game's profiles (`protocol/v1/lapis-sync.md` §3.5), inside the
//! caller's transaction.

use std::collections::BTreeMap;

use lapis_domain::{
    BlobRef, ConfigProfile, OpChange, OpKind, ProfileBlobs, is_blob_hex, profile_op_value,
};
use rusqlite::{OptionalExtension, Transaction};
use serde_json::Value;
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
    let mut appended = 0;
    for profile in &profiles {
        let entity = profile.id.to_string();
        let latest = latest_value_in(tx, OpKind::ConfigProfile, &entity)?;
        let mut copies = blobs.get(&profile.id).cloned().unwrap_or_default();
        add_received_copies(
            profile,
            latest.as_ref().and_then(Option::as_ref),
            &mut copies,
        );
        let value = profile_op_value(game_id, profile, &copies);
        if latest != Some(Some(value.clone())) {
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

/// A file stored as `sync/<profileId>/<blob>` came from a received op: its blob and size are
/// the ones that op carried, so that a profile not yet materialised here is not sent back.
fn add_received_copies(
    profile: &ConfigProfile,
    latest: Option<&Value>,
    copies: &mut BTreeMap<String, BlobRef>,
) {
    let carried = latest
        .and_then(|value| value.get("files"))
        .and_then(Value::as_array);
    for file in &profile.files {
        if copies.contains_key(&file.stored_path) {
            continue;
        }
        let Some(blob) = file
            .stored_path
            .strip_prefix(&format!("sync/{}/", profile.id))
            .filter(|blob| is_blob_hex(blob))
        else {
            continue;
        };
        let size = carried.into_iter().flatten().find_map(|entry| {
            (entry.get("blob").and_then(Value::as_str) == Some(blob))
                .then(|| entry.get("sizeBytes").and_then(Value::as_u64))
                .flatten()
        });
        if let Some(size_bytes) = size {
            let blob = blob.to_owned();
            let copy = BlobRef {
                blob,
                size_bytes,
                media_type: None,
            };
            copies.insert(file.stored_path.clone(), copy);
        }
    }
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
