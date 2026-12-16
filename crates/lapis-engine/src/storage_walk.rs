//! Measuring the disk: one walk over every folder the engine keeps data in.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::Utc;
use lapis_extensions::EXTENSION_DATA_FOLDER;
use lapis_transfers::job_folders;

use crate::engine::Inner;
use crate::media::MEDIA_FOLDER;
use crate::storage_dto::{StorageCategories, StorageCategory, StorageUsage};
use crate::{EngineError, Result};

const DATABASE: &str = "records.db";
const SNAPSHOT_FOLDERS: [&str; 4] = [
    "save-snapshots",
    "blobs",
    "config-profiles",
    "config-sessions",
];
const GAME_CACHE: &str = "exe-cache";
const LIBRARY_FOLDERS: [&str; 4] = [".lapis", "cache", "metadata-staging", "overlay-staging"];

/// The bytes and the files under `root`, links not followed and what can't be read left out.
/// A file counts as itself, a missing `root` as nothing. `None` as soon as `stop` is set.
pub(crate) fn tree_size(root: &Path, stop: &AtomicBool) -> Option<(u64, u64)> {
    let (mut bytes, mut files) = (0_u64, 0_u64);
    let mut pending = vec![root.to_path_buf()];
    while let Some(path) = pending.pop() {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.is_file() {
            bytes = bytes.saturating_add(metadata.len());
            files += 1;
            continue;
        }
        if !metadata.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            match entry.metadata() {
                Ok(m) if m.is_dir() => pending.push(entry.path()),
                Ok(m) if m.is_file() => {
                    bytes = bytes.saturating_add(m.len());
                    files += 1;
                }
                _ => {}
            }
        }
    }
    Some((bytes, files))
}

/// Walks the folders of every category. Fails with `engine.shuttingDown` when the engine
/// began closing meanwhile.
pub(crate) fn measure(inner: &Inner) -> Result<StorageUsage> {
    let stop = &inner.closing;
    let data = &inner.data_dir;
    let games = inner.store.games()?;

    let mut installs: Vec<PathBuf> = Vec::new();
    let mut with_install_dir = 0;
    for dir in games.iter().filter_map(|g| g.install_dir.as_ref()) {
        with_install_dir += 1;
        if !installs.iter().any(|seen| same_path(seen, dir)) {
            installs.push(dir.clone());
        }
    }
    installs.push(data.join(GAME_CACHE));
    let games_row = StorageCategory::of(sum(&installs, stop)?.0, with_install_dir);

    let folders: Vec<PathBuf> = SNAPSHOT_FOLDERS.iter().map(|f| data.join(f)).collect();
    let saves = inner.store.blob_roots()?.manifests.len();
    let snapshots = StorageCategory::of(sum(&folders, stop)?.0, saves);

    let jobs = inner.store.transfers(None, u32::MAX)?;
    let staged: Vec<PathBuf> = jobs.iter().flat_map(job_folders).collect();
    let transfers = StorageCategory::of(sum(&staged, stop)?.0, jobs.len());

    let mut roots = inner.manager.roots().to_vec();
    roots.push(data.join(EXTENSION_DATA_FOLDER));
    let extensions = StorageCategory::of(sum(&roots, stop)?.0, inner.manager.list()?.len());

    let (media_bytes, media_files) = sum(&[data.join(MEDIA_FOLDER)], stop)?;
    let media = StorageCategory::of(
        media_bytes,
        usize::try_from(media_files).unwrap_or(usize::MAX),
    );

    let mut library: Vec<PathBuf> = [DATABASE, "records.db-wal", "records.db-shm"]
        .iter()
        .map(|f| data.join(f))
        .collect();
    library.extend(LIBRARY_FOLDERS.iter().map(|f| data.join(f)));
    let library = StorageCategory::of(sum(&library, stop)?.0, games.len());

    Ok(StorageUsage {
        measured_at: Utc::now(),
        categories: StorageCategories {
            games: games_row,
            snapshots,
            transfers,
            extensions,
            media,
            library,
        },
    })
}

/// Bytes and files under all of `roots`.
fn sum(roots: &[PathBuf], stop: &AtomicBool) -> Result<(u64, u64)> {
    let (mut bytes, mut files) = (0_u64, 0_u64);
    for root in roots {
        let (b, f) = tree_size(root, stop).ok_or_else(EngineError::shutting_down)?;
        bytes = bytes.saturating_add(b);
        files = files.saturating_add(f);
    }
    Ok((bytes, files))
}

/// Whether two paths name the same place, as the platform spells names.
fn same_path(a: &Path, b: &Path) -> bool {
    let key = |path: &Path| -> Vec<String> {
        path.components()
            .filter(|c| !matches!(c, Component::CurDir))
            .map(|c| {
                let name = c.as_os_str().to_string_lossy();
                if cfg!(windows) {
                    name.to_lowercase()
                } else {
                    name.into_owned()
                }
            })
            .collect()
    };
    key(a) == key(b)
}

#[cfg(test)]
#[path = "storage_walk_tests.rs"]
mod tests;
