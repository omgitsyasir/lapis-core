//! Saves of every device (`protocol/v1/lapis-sync.md` §3.6, §5.1): the nodes of a game's
//! history, and bringing one here.

use std::collections::HashMap;
use std::sync::Arc;

use lapis_domain::is_blob_hex;
use lapis_saves::SnapshotStore;
use lapis_store::{SaveNodeRow, Store, StoreError};
use uuid::Uuid;

use crate::engine::Inner;
use crate::sync_blobs::ensure_save;
use crate::sync_effects::blocking;
use crate::sync_save_dto::SaveNodeDto;
use crate::{LapisEngine, Result};

/// Where a game's snapshots are kept.
pub(crate) fn snapshots(inner: &Inner, game_id: Uuid) -> SnapshotStore {
    SnapshotStore::new(&inner.data_dir.join("save-snapshots"), game_id)
}

/// What each device calls itself, by id.
pub(crate) fn device_names(store: &Store) -> Result<HashMap<String, String>> {
    let rows = store.devices()?;
    let named = rows
        .into_iter()
        .filter_map(|row| row.value.map(|value| (row.device_id, value.name)));
    Ok(named.collect())
}

/// The node `save_id` of `game_id`; `saves.snapshotMissing` when the history has none.
pub(crate) fn node_of(store: &Store, game_id: Uuid, save_id: &str) -> Result<SaveNodeRow> {
    let found = store.save_node(game_id, save_id)?;
    found.ok_or_else(|| {
        StoreError::NotFound {
            entity: "save node",
            id: save_id.to_owned(),
        }
        .into()
    })
}

/// For `restore_saves`: when `save_id` names a node of the shared history, its blobs are
/// fetched, the snapshot is made loadable, and the id of that snapshot is the one to restore.
/// Anything else is returned as it came.
pub(crate) async fn restorable(
    inner: &Arc<Inner>,
    game_id: Uuid,
    save_id: String,
) -> Result<String> {
    if !is_blob_hex(&save_id) {
        return Ok(save_id);
    }
    let wanted = save_id.clone();
    let row = blocking(inner, move |inner| {
        Ok(inner.store.save_node(game_id, &wanted)?)
    })
    .await?;
    let Some(row) = row else {
        return Ok(save_id);
    };
    ensure_save(inner, game_id, &row.node, &row.manifest).await?;
    blocking(inner, move |inner| {
        Ok(snapshots(inner, game_id).import_manifest(&row.manifest)?)
    })
    .await
}

impl LapisEngine {
    /// Every node of a game's save history, from every device, newest first.
    pub async fn save_nodes(&self, game_id: Uuid) -> Result<Vec<SaveNodeDto>> {
        self.blocking(move |inner| {
            let names = device_names(&inner.store)?;
            let snapshots = snapshots(inner, game_id);
            let rows = inner.store.save_nodes(game_id)?;
            Ok(rows
                .into_iter()
                .map(|row| {
                    let blobs_local = snapshots
                        .missing_blobs(&row.manifest)
                        .is_ok_and(|missing| missing.is_empty());
                    SaveNodeDto {
                        device_name: names.get(&row.device_id).cloned(),
                        is_head: !row.head_of.is_empty(),
                        save_id: row.node,
                        parents: row.parents,
                        device_id: row.device_id,
                        saved_at: row.saved_at,
                        label: row.label,
                        reason: row.reason,
                        size_bytes: row.size_bytes,
                        playtime_seconds: row.playtime_seconds,
                        conflict: row.conflict,
                        head_of: row.head_of,
                        blobs_local,
                    }
                })
                .collect())
        })
        .await
    }

    /// Fetches the manifest and every file of a node of the save history, announcing
    /// `saveFetchProgress`. `sync.blobMissing` when no instance delivers one.
    pub async fn fetch_save(&self, game_id: Uuid, save_id: &str) -> Result<()> {
        let save_id = save_id.to_owned();
        self.run(|inner| async move {
            let wanted = save_id.clone();
            let row =
                blocking(&inner, move |inner| node_of(&inner.store, game_id, &wanted)).await?;
            ensure_save(&inner, game_id, &save_id, &row.manifest).await
        })
        .await
    }
}

#[cfg(test)]
#[path = "sync_saves_tests.rs"]
mod tests;
