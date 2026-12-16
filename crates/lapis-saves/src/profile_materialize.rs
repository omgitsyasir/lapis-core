//! Writing the config profile files that arrived as blob references
//! (`protocol/v1/lapis-sync.md` §3.5). A received profile names its files
//! `sync/<profileId>/<blob>` under the game's profile folder; this puts the bytes there once
//! the blob is in the store, and removes copies no profile names any more.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use lapis_domain::{ConfigProfile, is_blob_hex};
use lapis_fs::{BlobStore, copy_atomic, hash_file, remove_file_if_exists};
use lapis_store::Store;
use uuid::Uuid;

use crate::Result;

/// What [`materialize_profiles`] did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MaterializeReport {
    /// Files written from the blob store.
    pub written: u32,
    /// Files whose blob is not in the store (or failed its check); a later call tries again.
    pub missing: u32,
    /// Files removed because no profile names them.
    pub pruned: u32,
}

/// Writes every received profile file that is not on disk yet, for every game, and prunes the
/// `sync/` folders. A copy that exists is left alone even when its content changed: a session
/// may have written edits back, and publishing hashes it anew.
pub fn materialize_profiles(
    store: &Store,
    data_dir: &Path,
    blobs: &BlobStore,
) -> Result<MaterializeReport> {
    let mut report = MaterializeReport::default();
    for game in store.games()? {
        let folder = data_dir.join("config-profiles").join(game.id.to_string());
        write_missing(&folder, blobs, &game.config_profiles, &mut report)?;
        prune(&folder, &game.config_profiles, &mut report);
    }
    Ok(report)
}

/// `sync/<profileId>/<blob>` as the profile id and blob, or `None` for any other path.
fn received(stored_path: &str) -> Option<(Uuid, &str)> {
    let mut parts = stored_path.split('/');
    let (Some("sync"), Some(id), Some(blob), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let id = Uuid::parse_str(id).ok()?;
    is_blob_hex(blob).then_some((id, blob))
}

fn write_missing(
    folder: &Path,
    blobs: &BlobStore,
    profiles: &[ConfigProfile],
    report: &mut MaterializeReport,
) -> Result<()> {
    for profile in profiles {
        for file in &profile.files {
            let Some((id, blob)) = received(&file.stored_path) else {
                continue;
            };
            if id != profile.id {
                continue;
            }
            let target = folder.join(&file.stored_path);
            if fs::symlink_metadata(&target).is_ok() {
                continue;
            }
            if !blobs.contains(blob) {
                report.missing += 1;
                continue;
            }
            copy_atomic(&blobs.path(blob)?, &target)?;
            if hash_file(&target)?.1 == blob {
                report.written += 1;
            } else {
                remove_file_if_exists(&target)?;
                report.missing += 1;
            }
        }
    }
    Ok(())
}

/// Removes the regular files under `sync/<profileId>/` that no profile file names. Folders,
/// links and anything outside `sync/` stay.
fn prune(folder: &Path, profiles: &[ConfigProfile], report: &mut MaterializeReport) {
    let named: BTreeSet<&str> = profiles
        .iter()
        .flat_map(|profile| &profile.files)
        .map(|file| file.stored_path.as_str())
        .collect();
    let sync = folder.join("sync");
    if !fs::symlink_metadata(&sync).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(profile_folders) = fs::read_dir(&sync) else {
        return;
    };
    for entry in profile_folders.flatten() {
        let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let Ok(files) = fs::read_dir(entry.path()) else {
            continue;
        };
        for file in files.flatten() {
            let Some(name) = file.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let key = format!("sync/{id}/{name}");
            let plain = file.file_type().is_ok_and(|kind| kind.is_file());
            if plain && !named.contains(key.as_str()) && remove_file_if_exists(&file.path()).is_ok()
            {
                report.pruned += 1;
            }
        }
    }
}

#[cfg(test)]
#[path = "profile_materialize_tests.rs"]
mod tests;
