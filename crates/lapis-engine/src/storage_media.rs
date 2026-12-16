//! Giving back the disk of media nothing names any more.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::PoisonError;
use std::sync::atomic::AtomicBool;

use crate::engine::Inner;
use crate::storage_walk::tree_size;
use crate::{LapisEngine, Result};

impl LapisEngine {
    /// Removes the media that no record names: the folders of games no longer in the
    /// library, and the files directly in a game's media folder that none of its artwork
    /// names. A file a record still names stays, even when the record also has a `remoteUrl`,
    /// and so do the folders `user/`, `achievements/` and `dlc/`. No record changes. Returns
    /// the bytes freed. Since 0.1.0-beta.10.
    pub async fn clear_media_cache(&self) -> Result<u64> {
        self.blocking(|inner| {
            let freed = clear(inner);
            inner.storage.forget();
            freed
        })
        .await
    }
}

fn clear(inner: &Inner) -> Result<u64> {
    // Or a copy another call has made and not yet recorded would count as orphaned.
    let _one_at_a_time = inner.artwork.lock().unwrap_or_else(PoisonError::into_inner);
    let games = inner.store.games()?;
    let root = inner.media_root();
    let Ok(entries) = fs::read_dir(&root) else {
        return Ok(0);
    };
    let folders: HashSet<String> = games.iter().map(|g| g.id.to_string()).collect();
    let mut freed = 0_u64;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // A link, junction or anything else that is not a plain folder or file is left alone:
        // what it leads to is not the engine's.
        let Ok(kind) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !kind.is_dir() && !kind.is_file() {
            continue;
        }
        let is_folder = kind.is_dir();
        if !folders.contains(&name) || !is_folder {
            freed = freed.saturating_add(remove_entry(&entry.path(), is_folder));
        }
    }
    for game in &games {
        let named: HashSet<&str> = game
            .artwork
            .media_paths()
            .filter_map(|path| path.rsplit('/').next())
            .collect();
        let folder = root.join(game.id.to_string());
        freed = freed.saturating_add(remove_unnamed(&folder, &named));
    }
    Ok(freed)
}

/// Removes the plain files of `folder` not in `named`; folders stay.
fn remove_unnamed(folder: &Path, named: &HashSet<&str>) -> u64 {
    // A link here would lead outside the media folder.
    if !fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return 0;
    };
    let mut freed = 0_u64;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let kept = name.to_str().is_some_and(|n| named.contains(n));
        let plain = entry.file_type().is_ok_and(|t| !t.is_dir());
        if !kept && plain {
            freed = freed.saturating_add(remove_entry(&entry.path(), false));
        }
    }
    freed
}

/// Removes a file, link or folder tree, returning the bytes that went; what can't be removed
/// is left and not counted.
fn remove_entry(path: &Path, folder: bool) -> u64 {
    if folder {
        let never = AtomicBool::new(false);
        let size = tree_size(path, &never).map_or(0, |(bytes, _)| bytes);
        return if fs::remove_dir_all(path).is_ok() {
            size
        } else {
            0
        };
    }
    let size = fs::symlink_metadata(path).map_or(0, |m| if m.is_file() { m.len() } else { 0 });
    if lapis_fs::remove_file_if_exists(path).is_ok() {
        size
    } else {
        0
    }
}

#[cfg(test)]
#[path = "storage_media_tests.rs"]
mod tests;
