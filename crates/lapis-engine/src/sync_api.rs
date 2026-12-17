//! Syncing as a host drives it: status, passes, and ops carried without a transport
//! (`protocol/v1/lapis-sync.md` §5.1).

use chrono::{DateTime, Utc};
use lapis_domain::{ChangeBatch, Dataset, MAX_BATCH_OPS, VersionVector};

use crate::engine::Inner;
use crate::remote_dto::RemoteDto;
use crate::sync_blobs::missing_wanted;
use crate::sync_conductor::sync_now;
use crate::sync_dto::{
    ApplyReport, SyncEventState, SyncPassReport, SyncStatusDto, SyncStatusState,
};
use crate::sync_effects::merge;
use crate::{EngineError, LapisEngine, Result};

fn count(items: usize) -> u32 {
    u32::try_from(items).unwrap_or(u32::MAX)
}

/// How the instances' last passes add up.
fn state_of(inner: &Inner) -> SyncStatusState {
    if inner.sync.transports().is_empty() {
        return SyncStatusState::Disabled;
    }
    if !inner.sync.running().is_empty() {
        return SyncStatusState::Syncing;
    }
    let lasts: Vec<SyncEventState> = inner
        .sync
        .transports()
        .iter()
        .filter_map(|t| inner.sync.last(t.remote_id()))
        .collect();
    let failed = |state: &&SyncEventState| {
        matches!(
            state,
            SyncEventState::Error | SyncEventState::AuthRequired | SyncEventState::Locked
        )
    };
    if lasts.iter().any(|state| failed(&state)) {
        SyncStatusState::Error
    } else if lasts.contains(&SyncEventState::Offline) {
        SyncStatusState::Offline
    } else {
        SyncStatusState::Idle
    }
}

fn status(inner: &Inner) -> Result<SyncStatusDto> {
    let transports = inner.sync.transports();
    let carried: Vec<(String, Vec<Dataset>)> = transports
        .iter()
        .map(|t| (t.remote_id().to_owned(), t.datasets()))
        .collect();
    let mut last_sync_at: Option<DateTime<Utc>> = None;
    for transport in &transports {
        let ok = inner.store.remote_state(transport.remote_id())?.last_ok_at;
        last_sync_at = last_sync_at.max(ok);
    }
    Ok(SyncStatusDto {
        state: state_of(inner),
        device_id: inner.device_id.clone(),
        clock: inner.store.clock()?.to_string(),
        pending_ops: inner.store.pending_by_game(&carried)?.total,
        last_sync_at,
        conflicts: count(inner.store.save_conflicts(None)?.len()),
        missing_blobs: count(missing_wanted(&inner.store, &inner.data_dir)?.len()),
        initial_pull_done: crate::sync_initial::done(&inner.store)?,
        remotes: inner
            .remotes
            .instances()
            .iter()
            .map(|i| RemoteDto::build(inner, i))
            .collect::<Result<_>>()?,
    })
}

impl LapisEngine {
    /// How syncing stands: whether any instance is set up, what is waiting, and what is open.
    pub async fn sync_status(&self) -> Result<SyncStatusDto> {
        self.blocking(status).await
    }

    /// The ops written since `since`, at most `limit` (default and most 2000), in the order
    /// each device wrote them. `next` is what to ask with next; `more` says there are more.
    pub async fn export_changes(
        &self,
        since: VersionVector,
        limit: Option<u32>,
    ) -> Result<ChangeBatch> {
        let most = u32::try_from(MAX_BATCH_OPS).unwrap_or(u32::MAX);
        let limit = limit.unwrap_or(most).min(most);
        self.blocking(move |inner| Ok(inner.store.export_changes(&since, limit)?))
            .await
    }

    /// Stores and applies a batch another engine exported. A batch over the limits or with a
    /// malformed op is refused whole (`sync.invalidBatch`) and nothing is stored.
    pub async fn apply_changes(&self, batch: ChangeBatch) -> Result<ApplyReport> {
        batch.check().map_err(EngineError::invalid_batch)?;
        self.run(|inner| async move {
            let ops = batch.ops.clone();
            let applied = merge(&inner, "applyChanges", &batch.ops, move |store| {
                let (received, report) = store.receive_from(None, &ops)?;
                Ok((Some(received), report))
            })
            .await?;
            let duplicates = applied.received.as_ref().map_or(0, |r| r.duplicates);
            let report = &applied.report;
            let missing = crate::sync_effects::blocking(&inner, |inner| {
                Ok(missing_wanted(&inner.store, &inner.data_dir)?.len())
            })
            .await?;
            Ok(ApplyReport {
                applied: report.applied,
                duplicates,
                deferred: report.deferred + count(report.invalid.len()),
                conflicts: report.conflicts_detected.clone(),
                missing_blobs: count(missing),
            })
        })
        .await
    }

    /// Runs a pass for one instance, or for every one, and returns when each has ended.
    /// Naming an instance whose pass failed is `sync.remoteFailed`; otherwise failures are in
    /// the report.
    pub async fn sync_now(&self, remote_id: Option<&str>) -> Result<SyncPassReport> {
        let remote_id = remote_id.map(str::to_owned);
        self.run(|inner| sync_now(inner, remote_id)).await
    }
}

#[cfg(test)]
#[path = "sync_api_tests.rs"]
mod tests;
