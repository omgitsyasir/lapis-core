//! Garbage collection of the blob store (`protocol/v1/lapis-sync.md` §4): mark what the
//! database and the snapshot folders refer to, sweep the rest once it is a day old.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime};

use lapis_domain::{SnapshotManifest, is_blob_hex};
use lapis_fs::{BLOB_GC_MIN_AGE, BlobStore, SweepReport};
use lapis_saves::{SavesError, snapshot_blob_roots};
use lapis_store::Store;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::Result;
use crate::engine::Inner;

/// How long after opening the first collection runs.
pub(crate) const GC_FIRST: Duration = Duration::from_secs(60);
/// How often it runs after that.
pub(crate) const GC_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Deletes the blobs nothing refers to that are at least [`BLOB_GC_MIN_AGE`] old at `now`.
/// Roots: the manifests of the save history and of each device's head and every file they
/// list, the files of live config profiles, and everything the `snapshots/*.json` of older
/// saves name, and what ops not yet pushed to every instance refer to. `.incoming/` is never
/// touched.
pub(crate) fn collect(store: &Store, data_dir: &Path, now: SystemTime) -> Result<SweepReport> {
    let blobs = BlobStore::in_data_dir(data_dir);
    let roots = store.blob_roots()?;
    // What ops not yet pushed to every instance refer to must survive until they are.
    let unpushed = store.unpushed_blob_roots()?;
    let mut keep: BTreeSet<String> = roots.blobs;
    keep.extend(unpushed.blobs);
    keep.extend(snapshot_blob_roots(&data_dir.join("save-snapshots"))?);
    for manifest in roots.manifests.iter().chain(&unpushed.manifests) {
        // A manifest that is missing or damaged names nothing we can keep.
        let Ok(bytes) = blobs.read_verified(manifest) else {
            continue;
        };
        if let Ok(parsed) = serde_json::from_slice::<SnapshotManifest>(&bytes) {
            let files = parsed.files.into_iter().map(|f| f.blake3);
            keep.extend(files.filter(|hash| is_blob_hex(hash)));
        }
    }
    Ok(blobs
        .sweep(&keep, BLOB_GC_MIN_AGE, now)
        .map_err(SavesError::from)?)
}

/// Runs [`collect`] after [`GC_FIRST`] and then every [`GC_EVERY`], holding the engine gate
/// while it does, until `stopping` turns true or the engine is gone. A failed run is not
/// reported: the next one tries again.
pub(crate) fn start(engine: Weak<Inner>, mut stopping: watch::Receiver<bool>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut wait = GC_FIRST;
        loop {
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                _ = stopping.wait_for(|stopping| *stopping) => return,
            }
            wait = GC_EVERY;
            let Some(inner) = engine.upgrade() else {
                return;
            };
            let Ok(permit) = inner.enter() else {
                return;
            };
            let work = Arc::clone(&inner);
            let _ = crate::blocking_count::spawn(move || {
                collect(&work.store, &work.data_dir, SystemTime::now())
            })
            .await;
            drop(permit);
        }
    })
}

#[cfg(test)]
#[path = "blob_gc_tests.rs"]
mod tests;
