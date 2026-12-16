//! How much disk the engine's data takes, and the actions that give some of it back.

#[cfg(test)]
use std::sync::atomic::AtomicU32;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use lapis_domain::TransferState;
use lapis_transfers::ManagerError;
use std::sync::{Mutex as StdMutex, PoisonError};

use tokio::sync::Mutex;

use crate::storage_dto::StorageUsage;
use crate::storage_walk::measure;
use crate::{EngineEvent, LapisEngine, Result};

/// The last walk, and the one that is running.
#[derive(Debug, Default)]
pub(crate) struct StorageCache {
    /// Held for the whole of a walk, so only one runs and a late caller waits for it.
    walk: Mutex<()>,
    /// The last walk's result.
    value: StdMutex<Option<StorageUsage>>,
    /// Counts finished walks.
    generation: AtomicU64,
    /// Counts the actions that changed the disk.
    changes: AtomicU64,
    #[cfg(test)]
    pub(crate) walks: AtomicU32,
}

impl StorageCache {
    fn cached(&self) -> Option<StorageUsage> {
        *self.value.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes that the disk changed and drops the cached walk. A walk that started earlier
    /// may have measured before the change, so it does not keep its result (see `keep`).
    pub(crate) fn forget(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
        *self.value.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// What a walk about to start passes to `keep`.
    fn started(&self) -> u64 {
        self.changes.load(Ordering::SeqCst)
    }

    /// Caches `usage` unless an action changed the disk since `started`.
    fn keep(&self, started: u64, usage: StorageUsage) {
        let mut value = self.value.lock().unwrap_or_else(PoisonError::into_inner);
        if self.changes.load(Ordering::SeqCst) == started {
            *value = Some(usage);
        }
    }
}

impl LapisEngine {
    /// What the data and install folders take, by category. The result of the last walk is
    /// served unless `refresh` asks for a new one; one walk runs at a time and a caller that
    /// arrives during it gets its result. Every finished walk is announced with
    /// [`EngineEvent::StorageUsageChanged`]. Since 0.1.0-beta.10.
    pub async fn storage_usage(&self, refresh: bool) -> Result<StorageUsage> {
        // Before waiting for the walk, so callers that start together see the same count.
        let seen = self.inner().storage.generation.load(Ordering::SeqCst);
        self.run(move |inner| async move {
            let cache = &inner.storage;
            let _walking = cache.walk.lock().await;
            let newer = cache.generation.load(Ordering::SeqCst) > seen;
            if let Some(usage) = cache.cached()
                && (!refresh || newer)
            {
                return Ok(usage);
            }
            #[cfg(test)]
            cache.walks.fetch_add(1, Ordering::SeqCst);
            let started = cache.started();
            let work = std::sync::Arc::clone(&inner);
            let usage = crate::blocking_count::spawn(move || measure(&work)).await??;
            cache.keep(started, usage);
            cache.generation.fetch_add(1, Ordering::SeqCst);
            inner.publish(EngineEvent::StorageUsageChanged { usage });
            Ok(usage)
        })
        .await
    }

    /// Runs the blob retention of `protocol/v1/lapis-sync.md` §4 now and returns the bytes it
    /// freed: blobs that no save history, device head, live profile, media override or
    /// unpushed op names and that are at least a day old. Since 0.1.0-beta.10.
    pub async fn prune_snapshots(&self) -> Result<u64> {
        self.blocking(|inner| {
            let freed = crate::blob_gc::collect(&inner.store, &inner.data_dir, SystemTime::now());
            // Whatever it did delete is gone, even when it then failed.
            inner.storage.forget();
            Ok(freed?.deleted_bytes)
        })
        .await
    }

    /// Removes the finished, failed and cancelled transfer jobs with the files they staged,
    /// and returns how many. Interrupted jobs, active ones and those half applied stay.
    /// Since 0.1.0-beta.10.
    pub async fn remove_finished_transfers(&self) -> Result<u32> {
        self.run(|inner| async move {
            let mut removed = 0_u32;
            let mut outcome = Ok(());
            for job in inner.transfers.jobs(u32::MAX).await? {
                let finished = matches!(
                    job.state,
                    TransferState::Completed | TransferState::Failed | TransferState::Cancelled
                );
                if !finished || job.pending_commit.is_some() {
                    continue;
                }
                match inner.transfers.discard(job.id).await {
                    Ok(()) => removed += 1,
                    // Someone discarded it first.
                    Err(ManagerError::NotFound(_)) => {}
                    Err(error) => {
                        outcome = Err(error);
                        break;
                    }
                }
            }
            inner.storage.forget();
            outcome?;
            Ok(removed)
        })
        .await
    }
}

#[cfg(test)]
#[path = "storage_actions_tests.rs"]
mod actions_tests;
#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
