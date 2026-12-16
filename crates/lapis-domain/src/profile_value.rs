//! A config profile as the value of a `configProfile` op (`protocol/v1/lapis-sync.md` §3.5).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use uuid::Uuid;

use crate::{BlobRef, ConfigProfile};

/// The stored copy of each profile file as a blob: profile id, then `stored_path`.
pub type ProfileBlobs = BTreeMap<Uuid, BTreeMap<String, BlobRef>>;

/// `{gameId, name, target, files: [{livePath, blob, sizeBytes}]}`, files in profile order.
/// A file whose stored copy is not in `blobs` carries only `livePath`.
pub fn profile_op_value(
    game_id: Uuid,
    profile: &ConfigProfile,
    blobs: &BTreeMap<String, BlobRef>,
) -> Value {
    let files: Vec<Value> = profile
        .files
        .iter()
        .map(|file| match blobs.get(&file.stored_path) {
            Some(copy) => json!({
                "livePath": file.live_path,
                "blob": copy.blob,
                "sizeBytes": copy.size_bytes,
            }),
            None => json!({ "livePath": file.live_path }),
        })
        .collect();
    json!({
        "gameId": game_id.to_string(),
        "name": profile.name,
        "target": serde_json::to_value(&profile.target).unwrap_or(Value::Null),
        "files": files,
    })
}

#[cfg(test)]
#[path = "profile_value_tests.rs"]
mod tests;
