//! Config profile copies as blobs: the profile folder stays the working copy a swap uses, and
//! its bytes are captured into the store whenever an op is written
//! (`protocol/v1/lapis-sync.md` §3.5, §4).

use std::collections::BTreeMap;
use std::path::Path;

use lapis_domain::{BlobRef, ConfigProfile, ProfileBlobs};
use lapis_fs::BlobStore;
use lapis_store::Store;
use uuid::Uuid;

use crate::Result;
use crate::snapshot::is_plain_relative;

/// Stores the copy of each profile file that exists under `config-profiles/<game>/` and
/// returns them by profile and stored path. A file that has no copy yet, or whose stored path
/// leaves the profile folder, is left out.
pub fn profile_blobs(
    data_dir: &Path,
    blobs: &BlobStore,
    game_id: Uuid,
    profiles: &[ConfigProfile],
) -> Result<ProfileBlobs> {
    let folder = data_dir.join("config-profiles").join(game_id.to_string());
    let mut stored = ProfileBlobs::new();
    for profile in profiles {
        let mut copies = BTreeMap::new();
        for file in &profile.files {
            let relative = file.stored_path.replace('\\', "/");
            if relative.is_empty() || !is_plain_relative(&relative) {
                continue;
            }
            let path = folder.join(&relative);
            let plain = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
            if !plain {
                continue;
            }
            let (blob, size_bytes) = blobs.put_file(&path)?;
            let copy = BlobRef {
                blob,
                size_bytes,
                media_type: None,
            };
            copies.insert(file.stored_path.clone(), copy);
        }
        if !copies.is_empty() {
            stored.insert(profile.id, copies);
        }
    }
    Ok(stored)
}

/// Brings the op log in step with the game's profiles as they are on disk: captures their
/// files into the store and appends the `configProfile` ops that differ. Returns how many
/// were appended.
pub fn publish_profiles(store: &Store, data_dir: &Path, game_id: Uuid) -> Result<u32> {
    let profiles = match store.game(game_id)? {
        Some(game) => game.config_profiles,
        None => return Ok(0),
    };
    let blobs = BlobStore::in_data_dir(data_dir);
    let stored = profile_blobs(data_dir, &blobs, game_id, &profiles)?;
    Ok(store.note_config_profiles(game_id, &stored)?)
}

#[cfg(test)]
#[path = "profile_blobs_tests.rs"]
mod tests;
