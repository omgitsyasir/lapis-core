//! Save conflicts: what diverged, and settling it (`protocol/v1/lapis-sync.md` §3.6, §5.1).

use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use lapis_domain::{Dataset, GameState, SaveLineageEntry, save_node_id};
use lapis_launch::LaunchRequest;
use lapis_saves::{LOCAL_PROVIDER, NodeTarget};
use lapis_store::{SaveNodeRow, StoreError};
use uuid::Uuid;

use crate::engine::Inner;
use crate::sync_blobs::ensure_save;
use crate::sync_effects::blocking;
use crate::sync_save_dto::{
    ConflictChoice, ConflictSide, ConflictSideKind, ResolveResult, SyncConflictDto,
};
use crate::sync_saves::{device_names, snapshots};
use crate::{EngineError, EngineEvent, LapisEngine, Result};

/// The heads of a conflict, read.
struct Heads {
    game_id: Uuid,
    installed: bool,
    own: String,
    nodes: Vec<SaveNodeRow>,
    names: std::collections::HashMap<String, String>,
}

fn newest(rows: impl Iterator<Item = SaveNodeRow>) -> Option<SaveNodeRow> {
    rows.max_by(|a, b| (a.saved_at, &a.node).cmp(&(b.saved_at, &b.node)))
}

impl LapisEngine {
    /// The open save conflicts of a game, or of every game.
    pub async fn list_conflicts(&self, game_id: Option<Uuid>) -> Result<Vec<SyncConflictDto>> {
        self.blocking(move |inner| {
            let store = &inner.store;
            let (own, names) = (store.device_id()?, device_names(store)?);
            let mut found = Vec::new();
            for conflict in store.save_conflicts(game_id)? {
                let mut sides = Vec::new();
                for head in &conflict.heads {
                    let Some(row) = store.save_node(conflict.game_id, head)? else {
                        continue;
                    };
                    let local = row.head_of.contains(&own);
                    let device_id = match local {
                        true => own.clone(),
                        false => row
                            .head_of
                            .first()
                            .cloned()
                            .unwrap_or_else(|| row.device_id.clone()),
                    };
                    sides.push(ConflictSide {
                        side: if local {
                            ConflictSideKind::Local
                        } else {
                            ConflictSideKind::Remote
                        },
                        save_id: row.node,
                        device_name: names.get(&device_id).cloned(),
                        device_id,
                        saved_at: row.saved_at,
                        size_bytes: row.size_bytes,
                        playtime_seconds: row.playtime_seconds,
                    });
                }
                sides.sort_by_key(|side| side.side == ConflictSideKind::Remote);
                found.push(SyncConflictDto {
                    id: conflict.id,
                    dataset: Dataset::Saves,
                    game_id: conflict.game_id,
                    detected_at: conflict.detected_at,
                    sides,
                });
            }
            Ok(found)
        })
        .await
    }

    /// Settles a save conflict by writing one merge node whose parents are every head:
    /// `keepLocal` keeps this device's saves, `keepRemote` restores the newest other head's,
    /// `keepBoth` keeps this device's and labels the other heads. Refused while the game runs.
    pub async fn resolve_conflict(
        &self,
        id: &str,
        choice: ConflictChoice,
    ) -> Result<ResolveResult> {
        let id = id.to_owned();
        self.run(|inner| resolve(inner, id, choice)).await
    }
}

fn read_heads(inner: &Inner, id: &str) -> Result<(Heads, String)> {
    let store = &inner.store;
    let conflict = store
        .save_conflicts(None)?
        .into_iter()
        .find(|conflict| conflict.id == id)
        .ok_or_else(|| EngineError::conflict_not_found(id))?;
    let game = store.game(conflict.game_id)?;
    let state = game.map(|game| game.state);
    if state.is_some_and(GameState::is_running) {
        return Err(StoreError::AlreadyRunning(conflict.game_id).into());
    }
    let mut nodes = Vec::new();
    for head in &conflict.heads {
        nodes.extend(store.save_node(conflict.game_id, head)?);
    }
    if nodes.len() != conflict.heads.len() {
        return Err(EngineError::conflict_not_found(id));
    }
    let heads = Heads {
        game_id: conflict.game_id,
        installed: state == Some(GameState::Installed),
        own: store.device_id()?,
        nodes,
        names: device_names(store)?,
    };
    Ok((heads, conflict.id))
}

async fn resolve(inner: Arc<Inner>, id: String, choice: ConflictChoice) -> Result<ResolveResult> {
    let wanted = id.clone();
    let (heads, conflict_id) = blocking(&inner, move |inner| read_heads(inner, &wanted)).await?;
    let local = heads
        .nodes
        .iter()
        .find(|row| row.head_of.contains(&heads.own))
        .cloned()
        .or_else(|| newest(heads.nodes.iter().cloned()))
        .ok_or_else(|| EngineError::conflict_not_found(&id))?;
    let others: Vec<&SaveNodeRow> = heads
        .nodes
        .iter()
        .filter(|r| r.node != local.node)
        .collect();
    let remote = newest(others.iter().map(|row| (*row).clone())).unwrap_or_else(|| local.clone());
    let parents: Vec<String> = heads.nodes.iter().map(|row| row.node.clone()).collect();
    let kept = match choice {
        ConflictChoice::KeepRemote => &remote,
        ConflictChoice::KeepLocal | ConflictChoice::KeepBoth => &local,
    };
    let labels = match choice {
        ConflictChoice::KeepBoth => others.iter().map(|row| label_of(row, &heads)).collect(),
        _ => Vec::new(),
    };
    let game_id = heads.game_id;
    ensure_save(&inner, game_id, &kept.node, &kept.manifest).await?;
    let target = NodeTarget::Merge {
        parents: parents.clone(),
        manifest: kept.manifest.clone(),
        labels,
    };
    let request = LaunchRequest {
        game_id,
        ..Default::default()
    };
    let now = Utc::now();
    match (choice, heads.installed) {
        (ConflictChoice::KeepRemote, true) => {
            let manifest = kept.manifest.clone();
            let save_id = blocking(&inner, move |inner| {
                Ok(snapshots(inner, game_id).import_manifest(&manifest)?)
            })
            .await?;
            inner
                .launcher
                .restore_node(request, save_id, target)
                .await?;
        }
        (ConflictChoice::KeepRemote, false) => {
            record_only(&inner, kept, &parents, &heads.own, now).await?;
        }
        _ => inner.launcher.record_merge(request, target, now).await?,
    }
    let save_id = save_node_id(&game_id, &kept.manifest, &parents);
    inner.publish(EngineEvent::ConflictResolved {
        conflict_id,
        game_id,
        save_id: save_id.clone(),
        by_device_id: heads.own,
    });
    inner.changed(game_id);
    Ok(ResolveResult { save_id })
}

/// `"<device name>, <savedAt>"`, naming a head that was kept apart.
fn label_of(row: &SaveNodeRow, heads: &Heads) -> (String, String) {
    let device = row.head_of.first().unwrap_or(&row.device_id);
    let name = heads.names.get(device).unwrap_or(device);
    let at = row.saved_at.to_rfc3339_opts(SecondsFormat::Secs, true);
    (row.node.clone(), format!("{name}, {at}"))
}

/// The merge node of a game that isn't installed here: nothing to restore, only the history.
async fn record_only(
    inner: &Arc<Inner>,
    kept: &SaveNodeRow,
    parents: &[String],
    own: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    let (game_id, manifest) = (kept.game_id, kept.manifest.clone());
    let (parents, own, size) = (parents.to_vec(), own.to_owned(), kept.size_bytes);
    blocking(inner, move |inner| {
        let save_id = snapshots(inner, game_id).import_manifest(&manifest)?;
        let entry = SaveLineageEntry {
            game_id,
            provider: LOCAL_PROVIDER.to_owned(),
            save_id,
            device_id: Some(own),
            saved_at: now,
            recorded_at: now,
            note: Some("merged".to_owned()),
            size_bytes: Some(size),
            ..Default::default()
        };
        inner
            .store
            .append_merge_save(&entry, &manifest, &parents, &[])?;
        Ok(())
    })
    .await
}

#[cfg(test)]
#[path = "sync_conflicts_tests.rs"]
mod tests;
