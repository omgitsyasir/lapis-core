//! What the engine does once ops were merged (`protocol/v1/lapis-sync.md` §3, §5.3): announce
//! what changed, log what was refused, write the files that arrived as blob references and
//! follow save histories another device moved on.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use chrono::Utc;
use lapis_domain::{
    Dataset, DiagnosticLevel, DiagnosticSource, HeadsOutcome, NewDiagnostic, SyncOp,
};
use lapis_fs::BlobStore;
use lapis_saves::materialize_profiles;
use lapis_store::{MergeReport, ReceivedOps, Store};
use serde_json::Value;
use uuid::Uuid;

use crate::diagnostics::entry;
use crate::engine::Inner;
use crate::media_blobs::materialize_media;
use crate::sync_push::op_game_id;
use crate::{EngineEvent, Result};

/// The most op ids a log entry names.
const LISTED: usize = 10;

/// A merge and what had to be known before it to report on it.
#[derive(Debug, Default)]
pub(crate) struct Applied {
    /// `None` when no ops were received (re-applying what waited).
    pub received: Option<ReceivedOps>,
    pub report: MergeReport,
    /// The games of the conflicts open before the merge, by conflict id.
    conflicts_before: BTreeMap<String, Uuid>,
    /// Launch action ids that became pending for a game through the merge.
    new_pending: Vec<(Uuid, Vec<String>)>,
}

/// [`LapisEngine::blocking`](crate::LapisEngine) for code that already holds the inner state.
pub(crate) async fn blocking<T: Send + 'static>(
    inner: &Arc<Inner>,
    work: impl FnOnce(&Inner) -> Result<T> + Send + 'static,
) -> Result<T> {
    let inner = Arc::clone(inner);
    crate::blocking_count::spawn(move || work(&inner)).await?
}

fn pending_ids(store: &Store, game: Uuid) -> BTreeSet<String> {
    let rows = store.pending_actions(game).unwrap_or_default();
    rows.into_iter().map(|row| row.action.id).collect()
}

/// Runs `merge` and acts on its outcome. `ops` are the received ops, for naming the games
/// whose pending actions to compare.
pub(crate) async fn merge(
    inner: &Arc<Inner>,
    source: &str,
    ops: &[Value],
    run: impl FnOnce(&Store) -> lapis_store::Result<(Option<ReceivedOps>, MergeReport)> + Send + 'static,
) -> Result<Applied> {
    let games: BTreeSet<Uuid> = ops
        .iter()
        .filter_map(|op| serde_json::from_value::<SyncOp>(op.clone()).ok())
        .filter_map(|op| op_game_id(&op))
        .collect();
    let applied = blocking(inner, move |inner| {
        let store = &inner.store;
        let conflicts_before = store
            .save_conflicts(None)?
            .into_iter()
            .map(|c| (c.id, c.game_id))
            .collect();
        let before: BTreeMap<Uuid, BTreeSet<String>> = games
            .iter()
            .map(|game| (*game, pending_ids(store, *game)))
            .collect();
        let (received, report) = run(store)?;
        let new_pending = before
            .into_iter()
            .filter_map(|(game, old)| {
                let new: Vec<String> = pending_ids(store, game).difference(&old).cloned().collect();
                (!new.is_empty()).then_some((game, new))
            })
            .collect();
        Ok(Applied {
            received,
            report,
            conflicts_before,
            new_pending,
        })
    })
    .await?;
    after_merge(inner, &applied, source).await;
    Ok(applied)
}

/// Applies the ops that were waiting and acts on the outcome: after a game exits, for the
/// profile ops that were held back while it ran, and its save state.
pub(crate) async fn reapply(inner: &Arc<Inner>, game: Option<Uuid>) -> Result<()> {
    merge(inner, "reapply", &[], move |store| {
        let mut report = store.apply_pending()?;
        if let Some(game) = game {
            absorb(&mut report, store.refresh_save_state(game)?);
        }
        Ok((None, report))
    })
    .await?;
    Ok(())
}

/// Adds what `more` found to `report`.
fn absorb(report: &mut MergeReport, more: MergeReport) {
    report.applied += more.applied;
    report.deferred += more.deferred;
    report.invalid.extend(more.invalid);
    report.dropped.extend(more.dropped);
    report.changed_games.extend(more.changed_games);
    report.removed_games.extend(more.removed_games);
    report.kept_deletes.extend(more.kept_deletes);
    report.conflicts_detected.extend(more.conflicts_detected);
    report.conflicts_cleared.extend(more.conflicts_cleared);
    report.fast_forwards.extend(more.fast_forwards);
    report.profiles_changed.extend(more.profiles_changed);
    report.media_changed.extend(more.media_changed);
    report.devices_changed |= more.devices_changed;
}

/// Acts on a merge's outcome: events, log entries, files, fast-forwards.
pub(crate) fn after_merge<'a>(
    inner: &'a Arc<Inner>,
    applied: &'a Applied,
    source: &'a str,
) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
    Box::pin(async move {
        let report = &applied.report;
        announce_games(inner, report);
        announce_conflicts(inner, applied).await;
        if report.devices_changed {
            inner.publish(EngineEvent::DevicesChanged);
        }
        inner.log.record(diagnostics(inner, applied, source)).await;
        if !report.media_changed.is_empty() || !report.profiles_changed.is_empty() {
            let _ = blocking(inner, |inner| {
                let _ = materialize_media(&inner.store, &inner.data_dir);
                let blobs = BlobStore::in_data_dir(&inner.data_dir);
                let _ = materialize_profiles(&inner.store, &inner.data_dir, &blobs);
                Ok(())
            })
            .await;
        }
        crate::sync_fast_forward::run(inner, &report.fast_forwards).await;
    })
}

fn announce_games(inner: &Inner, report: &MergeReport) {
    let mut changed: BTreeSet<Uuid> = report.changed_games.clone();
    changed.extend(&report.profiles_changed);
    changed.extend(&report.media_changed);
    changed.extend(&report.kept_deletes);
    for game in &report.removed_games {
        changed.remove(game);
        inner.publish(EngineEvent::GameStateChanged {
            game_id: *game,
            state: None,
        });
    }
    for game in changed {
        inner.changed(game);
    }
}

async fn announce_conflicts(inner: &Arc<Inner>, applied: &Applied) {
    let (detected, cleared) = (
        applied.report.conflicts_detected.clone(),
        applied.report.conflicts_cleared.clone(),
    );
    if detected.is_empty() && cleared.is_empty() {
        return;
    }
    let before = applied.conflicts_before.clone();
    let found = blocking(inner, move |inner| {
        let store = &inner.store;
        let open: BTreeMap<String, Uuid> = store
            .save_conflicts(None)?
            .into_iter()
            .map(|c| (c.id, c.game_id))
            .collect();
        let detected: Vec<(String, Uuid)> = detected
            .into_iter()
            .filter_map(|id| open.get(&id).map(|game| (id, *game)))
            .collect();
        let mut resolved = Vec::new();
        for id in cleared {
            let Some(game) = before.get(&id).copied() else {
                continue;
            };
            let HeadsOutcome::Single { node } = store.save_merge_state(game)? else {
                continue;
            };
            let by = store.save_node(game, &node)?.map(|row| row.device_id);
            resolved.push((id, game, node, by.unwrap_or_default()));
        }
        Ok((detected, resolved))
    })
    .await;
    let Ok((detected, resolved)) = found else {
        return;
    };
    for (conflict_id, game_id) in detected {
        inner.publish(EngineEvent::ConflictDetected {
            conflict_id,
            dataset: Dataset::Saves,
            game_id,
        });
    }
    for (conflict_id, game_id, save_id, by_device_id) in resolved {
        inner.publish(EngineEvent::ConflictResolved {
            conflict_id,
            game_id,
            save_id,
            by_device_id,
        });
    }
}

fn diagnostics(inner: &Inner, applied: &Applied, source: &str) -> Vec<NewDiagnostic> {
    let warn = |code: &str, message: String, game: Option<Uuid>| {
        let (level, from) = (DiagnosticLevel::Warning, DiagnosticSource::Engine);
        entry(level, from, code, message, game)
    };
    let report = &applied.report;
    let mut entries = Vec::new();
    let rejected = applied.received.as_ref().map_or(0, |r| r.rejected.len());
    if !report.invalid.is_empty() || rejected > 0 {
        let ids: Vec<&str> = report
            .invalid
            .iter()
            .take(LISTED)
            .map(|op| op.op_id.as_str())
            .collect();
        let count = report.invalid.len() + rejected;
        let message = format!(
            "{count} received ops can't be applied ({rejected} malformed); first: {}",
            ids.join(", ")
        );
        entries.push(warn("sync.invalidOp", message, None));
    }
    for game in &report.kept_deletes {
        let message =
            "a delete received from another device was not applied: the game has files here";
        entries.push(warn("sync.deleteKept", message.to_owned(), Some(*game)));
    }
    for dropped in &report.dropped {
        let message = format!(
            "a received value of {} was refused: {}",
            dropped.field, dropped.reason
        );
        let code = "sync.unsafeValueDropped";
        entries.push(warn(code, message, Some(dropped.game_id)));
    }
    if applied.received.as_ref().is_some_and(|r| r.skewed)
        && inner.sync.first_skew(source, Utc::now().date_naive())
    {
        let message = format!("the clock of a device behind {source} is far ahead of this one");
        entries.push(warn("sync.clockSkew", message, None));
    }
    for (game, ids) in &applied.new_pending {
        let message = format!(
            "{} launch actions from another device wait for approval",
            ids.len()
        );
        entries.push(warn("sync.actionsPending", message, Some(*game)));
    }
    entries
}

/// Acts on what applying the ops that waited at open found, without holding the open up.
pub(crate) fn after_open(inner: &Arc<Inner>, report: MergeReport) {
    let inner = Arc::clone(inner);
    tokio::spawn(async move {
        let Ok(_permit) = inner.enter() else { return };
        let applied = Applied {
            report,
            ..Applied::default()
        };
        after_merge(&inner, &applied, "open").await;
    });
}

#[cfg(test)]
#[path = "sync_effects_tests.rs"]
mod tests;
