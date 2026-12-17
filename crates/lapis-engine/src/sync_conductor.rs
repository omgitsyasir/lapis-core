//! Who syncs with what: the registered transports, the passes now running and the entry points
//! that start passes (`protocol/v1/lapis-sync.md` §6.6).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use chrono::NaiveDate;
use lapis_domain::{Dataset, GameSyncState};
use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

use crate::engine::Inner;
use crate::sync_backoff::Backoff;
use crate::sync_dto::{RemotePassReport, SyncEventError, SyncEventState, SyncPassReport};
use crate::sync_pass::{PassScope, run_pass};
use crate::sync_scheduler::Scheduler;
use crate::sync_transport::SyncTransport;
use crate::{EngineError, Result};

/// A pass in progress, for what asks whether a game is being synced.
#[derive(Debug, Clone)]
pub(crate) struct RunningPass {
    /// `None`: every game.
    pub game: Option<Uuid>,
    pub datasets: Vec<Dataset>,
}

#[derive(Debug, Default)]
pub(crate) struct SyncConductor {
    transports: RwLock<Vec<Arc<dyn SyncTransport>>>,
    /// One pass at a time for each instance.
    locks: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
    running: Mutex<Vec<(u64, RunningPass)>>,
    next: AtomicU64,
    /// How each instance's last pass ended.
    last: Mutex<HashMap<String, SyncEventState>>,
    /// Devices whose clock skew was reported, by UTC day: once a day is enough.
    skewed: Mutex<HashSet<(String, NaiveDate)>>,
    /// Games whose save history is ahead elsewhere but whose blobs were not all here.
    waiting: Mutex<BTreeSet<Uuid>>,
    /// What `gameChanged` last announced of each game's sync state (see `sync_state`).
    pub(crate) reported: Mutex<HashMap<Uuid, GameSyncState>>,
    /// When each instance may be tried again after a failed pass.
    pub(crate) backoff: Backoff,
    /// What starts passes by itself.
    pub(crate) schedule: Scheduler,
    /// Held while `sync.initialPull` is read and written, so two passes can't both announce a
    /// dataset.
    pub(crate) initial_pull: Mutex<()>,
}

/// Ends the pass it stands for when dropped.
#[derive(Debug)]
pub(crate) struct RunGuard<'a> {
    conductor: &'a SyncConductor,
    id: u64,
}

impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        let mut running = lock(&self.conductor.running);
        running.retain(|(id, _)| *id != self.id);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SyncConductor {
    /// Starts syncing with `transport`, replacing the instance of the same id. Called for
    /// each instance of a `Remote` extension; tests call it with a fake.
    pub(crate) fn register(&self, transport: Arc<dyn SyncTransport>) {
        let mut held = self
            .transports
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        held.retain(|t| t.remote_id() != transport.remote_id());
        held.push(transport);
    }

    /// Stops syncing with the instance; a pass already running finishes. False when there
    /// was none.
    pub(crate) fn unregister(&self, remote_id: &str) -> bool {
        let mut held = self
            .transports
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let before = held.len();
        held.retain(|t| t.remote_id() != remote_id);
        lock(&self.last).remove(remote_id);
        self.backoff.clear(remote_id);
        self.schedule.forget(remote_id);
        held.len() != before
    }

    pub(crate) fn transports(&self) -> Vec<Arc<dyn SyncTransport>> {
        let held = self
            .transports
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        held.clone()
    }

    pub(crate) fn transport(&self, remote_id: &str) -> Option<Arc<dyn SyncTransport>> {
        self.transports()
            .into_iter()
            .find(|t| t.remote_id() == remote_id)
    }

    /// The instances that carry `dataset`.
    pub(crate) fn carrying(&self, dataset: Dataset) -> Vec<Arc<dyn SyncTransport>> {
        let carries = |t: &Arc<dyn SyncTransport>| t.datasets().contains(&dataset);
        self.transports().into_iter().filter(carries).collect()
    }

    pub(crate) fn pass_lock(&self, remote_id: &str) -> Arc<AsyncMutex<()>> {
        let mut locks = lock(&self.locks);
        Arc::clone(locks.entry(remote_id.to_owned()).or_default())
    }

    pub(crate) fn begin(&self, pass: RunningPass) -> RunGuard<'_> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        lock(&self.running).push((id, pass));
        RunGuard {
            conductor: self,
            id,
        }
    }

    /// The passes running now.
    pub(crate) fn running(&self) -> Vec<RunningPass> {
        lock(&self.running).iter().map(|(_, p)| p.clone()).collect()
    }

    pub(crate) fn set_last(&self, remote_id: &str, state: SyncEventState) {
        lock(&self.last).insert(remote_id.to_owned(), state);
    }

    pub(crate) fn last(&self, remote_id: &str) -> Option<SyncEventState> {
        lock(&self.last).get(remote_id).copied()
    }

    /// Remembers that `game`'s fast-forward waits for blobs.
    pub(crate) fn wait_for_blobs(&self, game: Uuid) {
        lock(&self.waiting).insert(game);
    }

    /// The games waiting for blobs, forgotten as they are returned.
    pub(crate) fn take_waiting(&self) -> BTreeSet<Uuid> {
        std::mem::take(&mut *lock(&self.waiting))
    }

    /// True the first time `device` is reported for `day`.
    pub(crate) fn first_skew(&self, device: &str, day: NaiveDate) -> bool {
        lock(&self.skewed).insert((device.to_owned(), day))
    }
}

/// Runs a pass for each of `transports` in parallel and waits for all of them, in order.
async fn run_all(
    inner: &Arc<Inner>,
    transports: Vec<Arc<dyn SyncTransport>>,
    scope: &PassScope,
) -> Vec<RemotePassReport> {
    let mut tasks = Vec::new();
    for transport in transports {
        let id = transport.remote_id().to_owned();
        let task = tokio::spawn(run_pass(Arc::clone(inner), transport, scope.clone()));
        tasks.push((id, task));
    }
    let mut reports = Vec::new();
    for (id, task) in tasks {
        reports.push(match task.await {
            Ok(report) => report,
            Err(error) => {
                let mut report = RemotePassReport::new(&id);
                report.state = SyncEventState::Error;
                report.error = Some(SyncEventError {
                    code: "internal".to_owned(),
                    message: error.to_string(),
                });
                report
            }
        });
    }
    reports
}

/// `LapisEngine::sync_now`: a full pass for one instance or every instance.
pub(crate) async fn sync_now(
    inner: Arc<Inner>,
    remote_id: Option<String>,
) -> Result<SyncPassReport> {
    let chosen = match &remote_id {
        Some(id) => vec![
            inner
                .sync
                .transport(id)
                .ok_or_else(|| EngineError::remote_not_found(id))?,
        ],
        None => inner.sync.transports(),
    };
    // Asking for a pass is what a waiting instance was waiting for.
    for transport in &chosen {
        inner.sync.backoff.clear(transport.remote_id());
    }
    let remotes = run_all(&inner, chosen, &PassScope::full()).await;
    if remote_id.is_some()
        && let Some(error) = remotes.first().and_then(|report| report.error.as_ref())
    {
        return Err(EngineError::remote_failed(&error.code, &error.message));
    }
    Ok(SyncPassReport { remotes })
}

/// The post-exit sync of `game` (§5.5, §6.6): its saves first, on every instance that carries
/// them, then a full pass on those. Returns at once when no instance carries saves.
pub(crate) async fn post_exit(inner: Arc<Inner>, game: Uuid) {
    let carrying = inner.sync.carrying(Dataset::Saves);
    if carrying.is_empty() {
        return;
    }
    run_all(&inner, carrying.clone(), &PassScope::game_saves(game)).await;
    run_all(&inner, carrying, &PassScope::full()).await;
}
