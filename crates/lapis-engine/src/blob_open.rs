//! What opening does for the blob store: moves older snapshot files in, gives older saves
//! their nodes and publishes the config profiles as they are on disk
//! (`protocol/v1/lapis-sync.md` §3.5, §3.6, §4).

use std::fs;
use std::path::Path;

use lapis_fs::BlobStore;
use lapis_saves::{
    backfill_save_nodes, materialize_profiles, migrate_snapshot_blobs, publish_profiles,
};
use lapis_store::{MergeReport, Store, StoreError};

use crate::Result;
use crate::media_blobs::{adopt_media, materialize_media};

/// Creates `blobs/`, moves `save-snapshots/<game>/blobs/*` into it and attaches nodes to the
/// saves recorded before they existed. Safe to repeat. A file that can't be moved, or a save
/// whose snapshot can't be read, stays for the next open.
pub(crate) fn prepare_blobs(store: &Store, data_dir: &Path) -> Result<()> {
    let blobs = BlobStore::in_data_dir(data_dir);
    fs::create_dir_all(blobs.root()).map_err(StoreError::from)?;
    let snapshots = data_dir.join("save-snapshots");
    migrate_snapshot_blobs(&snapshots, &blobs)?;
    backfill_save_nodes(store, &snapshots, &blobs)?;
    Ok(())
}

/// Appends the `configProfile` ops of every game that its profiles on disk call for: what
/// changed while no engine was watching, such as the edits of a recovered session. One game's
/// failure doesn't stop the others.
pub(crate) fn publish_all_profiles(store: &Store, data_dir: &Path) {
    let Ok(games) = store.games() else {
        return;
    };
    for game in games {
        let _ = publish_profiles(store, data_dir, game.id);
    }
}

/// Applies the received ops that are waiting, adopts the media copies made before blob
/// references existed, and writes the media and config profile files that arrived as blob
/// references. Each step is independent and none can stop the open: what fails stays for the
/// next open, so a merge problem never keeps the library closed. Returns what applying found,
/// for the engine to act on once it is assembled.
pub(crate) fn merge_received(store: &Store, data_dir: &Path) -> Option<MergeReport> {
    let report = store.apply_pending().ok();
    let _ = adopt_media(store, data_dir);
    let _ = materialize_media(store, data_dir);
    let _ = materialize_profiles(store, data_dir, &BlobStore::in_data_dir(data_dir));
    report
}

#[cfg(test)]
#[path = "blob_open_tests.rs"]
mod tests;
