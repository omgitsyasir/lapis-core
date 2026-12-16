//! When passes start by themselves (`protocol/v1/lapis-sync.md` §6.6): after local changes,
//! on an interval, when a remote says it changed, at open, when the network returns, and when
//! a retry falls due. One task for the engine; the passes it starts run in parallel.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use lapis_domain::sync_interval_minutes;
use lapis_domain::{ConnectivityMode, DEFAULT_SYNC_INTERVAL_MINUTES, sync_interval_key};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::engine::Inner;
use crate::sync_change_watch::ChangeWatch;
use crate::sync_conductor::SyncConductor;
use crate::sync_effects::blocking;
use crate::sync_pass::{PassScope, run_pass};

/// How often the scheduler looks at the clock.
const TICK: Duration = Duration::from_millis(500);
/// How often it looks whether the op log grew.
const POLL_EVERY: Duration = Duration::from_secs(2);
/// `remoteChanged` notifications this close together make one pass.
pub(crate) const COALESCE: Duration = Duration::from_secs(1);

/// What the scheduler is asked for from elsewhere, and the passes it has running.
#[derive(Debug, Default)]
pub(crate) struct Scheduler {
    /// Instances whose remote said it changed (or that asked for a pass), by due time.
    requested: Mutex<HashMap<String, Instant>>,
    /// Instances with a pass started here; `true`: another was asked for meanwhile.
    active: Mutex<HashMap<String, bool>>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Scheduler {
    /// A pass of `remote_id` is wanted within [`COALESCE`]; a request already waiting covers it.
    pub(crate) fn request(&self, remote_id: &str) {
        let due = Instant::now() + COALESCE;
        locked(&self.requested)
            .entry(remote_id.to_owned())
            .or_insert(due);
    }

    fn take_requested(&self, now: Instant) -> Vec<String> {
        let mut requested = locked(&self.requested);
        let due: Vec<String> = requested
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for id in &due {
            requested.remove(id);
        }
        due
    }

    pub(crate) fn forget(&self, remote_id: &str) {
        locked(&self.requested).remove(remote_id);
    }

    fn finish(&self, remote_id: &str) {
        locked(&self.active).remove(remote_id);
    }

    /// Whether this call starts the pass loop of the instance; if one runs, it will go round
    /// once more instead.
    fn begin(&self, remote_id: &str) -> bool {
        let mut active = locked(&self.active);
        match active.get_mut(remote_id) {
            Some(again) => {
                *again = true;
                false
            }
            None => {
                active.insert(remote_id.to_owned(), false);
                true
            }
        }
    }

    /// Whether a pass loop of the instance is running now.
    fn is_active(&self, remote_id: &str) -> bool {
        locked(&self.active).contains_key(remote_id)
    }

    /// True when another pass was asked for while one ran; otherwise the loop is over.
    fn go_round(&self, remote_id: &str) -> bool {
        let mut active = locked(&self.active);
        match active.get_mut(remote_id) {
            Some(again) if *again => {
                *again = false;
                true
            }
            _ => {
                active.remove(remote_id);
                false
            }
        }
    }
}

impl SyncConductor {
    /// What the instance was waiting for has changed (`update_remote`, `set_remote_datasets`,
    /// a restart of its process): the wait ends and a pass is asked for.
    pub(crate) fn wake(&self, remote_id: &str) {
        self.backoff.clear(remote_id);
        self.schedule.request(remote_id);
    }

    /// The sidecar reported a new status (`statusChanged`, `authorized`): a wait for the user
    /// ends, and a pass is asked for when the instance is usable again.
    pub(crate) fn status_changed(&self, remote_id: &str, usable: bool) {
        if self.backoff.clear_user(remote_id) && usable {
            self.schedule.request(remote_id);
        }
    }
}

/// Starts a pass for the instance now, unless it waits or one is on the way.
fn launch(inner: &Arc<Inner>, remote_id: &str) {
    let now = Instant::now();
    if inner.sync.backoff.blocks(remote_id, now) || inner.sync.transport(remote_id).is_none() {
        return;
    }
    if !inner.sync.schedule.begin(remote_id) {
        return;
    }
    let (inner, id) = (Arc::clone(inner), remote_id.to_owned());
    tokio::spawn(async move {
        loop {
            // Held for the pass, so that a shutdown waits for it.
            let permit = inner.enter();
            let transport = inner.sync.transport(&id);
            let (Ok(_permit), Some(transport)) = (permit, transport) else {
                inner.sync.schedule.finish(&id);
                return;
            };
            run_pass(Arc::clone(&inner), transport, PassScope::full()).await;
            if !inner.sync.schedule.go_round(&id) {
                return;
            }
        }
    });
}

async fn interval(inner: &Arc<Inner>) -> Duration {
    let stored = blocking(inner, |inner| {
        Ok(inner.store.setting(&sync_interval_key())?)
    })
    .await
    .ok()
    .flatten();
    let minutes = sync_interval_minutes(stored);
    Duration::from_secs(u64::from(minutes.max(1)) * 60)
}

async fn newest_op(inner: &Arc<Inner>) -> Option<i64> {
    blocking(inner, |inner| Ok(inner.store.newest_op_seq()?))
        .await
        .ok()
}

/// Whether the instance's process is up, so that its open pass can run. Transports that no
/// process serves are always ready.
fn ready(inner: &Inner, remote_id: &str) -> bool {
    let Some(instance) = inner.remotes.instance(remote_id) else {
        return true;
    };
    let daemon = inner.remotes.daemon(&instance.extension());
    daemon.is_some_and(|d| d.state() == lapis_extensions::DaemonState::Running)
}

/// What the task remembers between ticks.
struct Cycle {
    watch: ChangeWatch,
    polled: Option<Instant>,
    periodic: Instant,
    opening: BTreeSet<String>,
}

async fn tick(inner: &Arc<Inner>, cycle: &mut Cycle) {
    let now = Instant::now();
    let mut fire: BTreeSet<String> = BTreeSet::new();
    if cycle
        .polled
        .is_none_or(|at| now.duration_since(at) >= POLL_EVERY)
    {
        cycle.polled = Some(now);
        if let Some(newest) = newest_op(inner).await {
            cycle.watch.observe(newest, now);
        }
    }
    let everyone = || -> Vec<String> {
        let all = inner.sync.transports();
        all.iter().map(|t| t.remote_id().to_owned()).collect()
    };
    if cycle.watch.due(now) {
        fire.extend(everyone());
    }
    if now >= cycle.periodic {
        cycle.periodic = now + interval(inner).await;
        fire.extend(everyone());
    }
    fire.extend(inner.sync.schedule.take_requested(now));
    // A retry whose pass is still running is not asked for again: that would only make a
    // second pass right after the first.
    let retries = inner.sync.backoff.due_retries(now);
    fire.extend(
        retries
            .into_iter()
            .filter(|id| !inner.sync.schedule.is_active(id)),
    );
    let opened: Vec<String> = cycle
        .opening
        .iter()
        .filter(|id| ready(inner, id) || inner.sync.transport(id).is_none())
        .cloned()
        .collect();
    for id in opened {
        cycle.opening.remove(&id);
        fire.insert(id);
    }
    for id in fire {
        launch(inner, &id);
    }
}

/// Runs the scheduler until `stopping` turns true or the engine is gone.
pub(crate) fn start(
    engine: Weak<Inner>,
    mut stopping: watch::Receiver<bool>,
    mut connectivity: watch::Receiver<lapis_domain::ConnectivityState>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let Some(first) = engine.upgrade() else {
            return;
        };
        let mut cycle = Cycle {
            watch: ChangeWatch::default(),
            polled: None,
            periodic: Instant::now()
                + Duration::from_secs(u64::from(DEFAULT_SYNC_INTERVAL_MINUTES) * 60),
            opening: first
                .remotes
                .instances()
                .iter()
                .map(|i| i.remote_id())
                .collect(),
        };
        cycle.periodic = Instant::now() + interval(&first).await;
        drop(first);
        let mut offline = connectivity.borrow().mode == ConnectivityMode::ServerOffline;
        loop {
            let back = tokio::select! {
                () = tokio::time::sleep(TICK) => false,
                changed = connectivity.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let now_offline = connectivity.borrow().mode == ConnectivityMode::ServerOffline;
                    let back = offline && !now_offline;
                    offline = now_offline;
                    back
                }
                _ = stopping.wait_for(|stopping| *stopping) => return,
            };
            let Some(inner) = engine.upgrade() else {
                return;
            };
            if back {
                for id in inner.sync.backoff.reconnected(Instant::now()) {
                    launch(&inner, &id);
                }
            }
            tick(&inner, &mut cycle).await;
        }
    })
}

#[cfg(test)]
#[path = "sync_scheduler_tests.rs"]
mod tests;
