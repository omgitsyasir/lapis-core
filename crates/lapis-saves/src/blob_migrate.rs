//! Moving what earlier builds kept per game into the shared blob store, and giving the saves
//! they recorded their nodes in the content-addressed history
//! (`protocol/v1/lapis-sync.md` §3.6, §4).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use lapis_domain::is_blob_hex;
use lapis_fs::BlobStore;
use lapis_store::Store;

use crate::error::at;
use crate::{Result, Snapshot, SnapshotStore};

/// What a move of `save-snapshots/<game>/blobs/*` into the store did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MigrateReport {
    /// Files now in the store that were not.
    pub moved: u64,
    /// Files whose blob was in the store already; the old copy is gone.
    pub already: u64,
    /// Files that are not what their name says; left where they are.
    pub corrupt: u64,
    /// Files that could not be moved or read.
    pub failed: u64,
}

fn entries(dir: &Path) -> Result<Vec<fs::DirEntry>> {
    match fs::read_dir(dir) {
        Ok(entries) => Ok(entries.filter_map(|entry| entry.ok()).collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(at(dir)(e)),
    }
}

/// Moves every `<store_dir>/<game>/blobs/<hash>` into `blobs`. A file that does not hash to
/// its name, or fails to move, stays and is counted. Cheap once done: nothing is left to look
/// at.
pub fn migrate_snapshot_blobs(store_dir: &Path, blobs: &BlobStore) -> Result<MigrateReport> {
    let mut report = MigrateReport::default();
    for game in entries(store_dir)? {
        let folder = game.path().join("blobs");
        for file in entries(&folder)? {
            let name = file.file_name().to_string_lossy().into_owned();
            if !is_blob_hex(&name) || !file.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let had = blobs.verify(&name).unwrap_or(false);
            match blobs.adopt(&file.path(), &name) {
                Ok(true) if had => report.already += 1,
                Ok(true) => report.moved += 1,
                Ok(false) => report.corrupt += 1,
                Err(_) => report.failed += 1,
            }
        }
        // Only while empty.
        let _ = fs::remove_dir(&folder);
    }
    Ok(report)
}

/// Gives this device's recorded local saves that have no node theirs, oldest first, so that
/// parents are attached before their children. A save whose snapshot cannot be loaded is
/// skipped and tried again next time. Returns how many got a node.
pub fn backfill_save_nodes(store: &Store, store_dir: &Path, blobs: &BlobStore) -> Result<u32> {
    let mut attached = 0;
    for (seq, entry) in store.saves_without_node()? {
        let snapshots = SnapshotStore::with_blobs(store_dir, blobs.clone(), entry.game_id);
        let Ok(snapshot) = snapshots.load(&entry.save_id) else {
            continue;
        };
        let manifest = snapshots.put_manifest(&snapshot)?;
        if store.attach_save_node(seq, &manifest)?.is_some() {
            attached += 1;
        }
    }
    Ok(attached)
}

/// Every file named by a `snapshots/*.json` manifest under `store_dir`, so that saves from
/// before nodes existed keep their files. Manifests that cannot be read are skipped.
pub fn snapshot_blob_roots(store_dir: &Path) -> Result<BTreeSet<String>> {
    let mut roots = BTreeSet::new();
    for game in entries(store_dir)? {
        for manifest in entries(&game.path().join("snapshots"))? {
            let Ok(bytes) = fs::read(manifest.path()) else {
                continue;
            };
            let Ok(snapshot) = serde_json::from_slice::<Snapshot>(&bytes) else {
                continue;
            };
            let hashes = snapshot.files.into_iter().map(|f| f.blake3);
            roots.extend(hashes.filter(|hash| is_blob_hex(hash)));
        }
    }
    Ok(roots)
}

#[cfg(test)]
#[path = "blob_migrate_tests.rs"]
mod tests;
