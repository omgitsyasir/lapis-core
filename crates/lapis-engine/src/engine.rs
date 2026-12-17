//! [`LapisEngine`]: the gate every operation goes through, and shutting down.

use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use lapis_domain::ConnectivityState;
use lapis_extensions::{ExtensionManager, ReleaseSource, SidecarHost};
use lapis_launch::GameLauncher;
use lapis_saves::HostEnv;
use lapis_store::{EngineLock, Store};
use lapis_transfers::TransferManager;
use tokio::runtime::Handle;
use tokio::sync::{OwnedRwLockReadGuard, RwLock, broadcast, mpsc, watch};
use uuid::Uuid;

use crate::achievement_ingest::Ingest;
use crate::blob_gc;
use crate::diagnostics::Log;
use crate::forward::Forwarder;
use crate::ipc::Ipc;
use crate::open::{Parts, open};
use crate::probe::Suggesters;
use crate::refresh::Refreshes;
use crate::remote_registry::Remotes;
use crate::sync_conductor::SyncConductor;
use crate::{EngineConfig, EngineError, EngineEvent, Result, StartupReport};

/// Events a slow receiver may fall behind by.
const EVENT_BACKLOG: usize = 256;

#[derive(Debug)]
pub(crate) struct Inner {
    pub store: Arc<Store>,
    pub manager: Arc<ExtensionManager>,
    pub sidecars: Arc<SidecarHost>,
    pub releases: Arc<dyn ReleaseSource>,
    /// Where suggestions come from: PCGamingWiki and the Ludusavi manifest.
    pub suggesters: Suggesters,
    /// The metadata refreshes now running.
    pub refreshes: Refreshes,
    pub transfers: TransferManager,
    pub launcher: GameLauncher,
    pub connectivity: watch::Sender<ConnectivityState>,
    /// Whether the lapis-p2p daemon can be reached. Not kept across runs.
    pub p2p_available: AtomicBool,
    pub data_dir: PathBuf,
    pub host: HostEnv,
    /// Names this device in what it records.
    pub device_id: String,
    /// The sync instances and the passes with them.
    pub sync: SyncConductor,
    /// The sync instances and the processes that serve them.
    pub remotes: Remotes,
    /// The processes of `Service` extensions.
    pub services: crate::services::Services,
    pub log: Arc<Log>,
    /// Held while artwork files and the record naming them change.
    pub artwork: Mutex<()>,
    /// The last storage walk.
    pub storage: crate::storage::StorageCache,
    /// The user identity: its key is in the keychain, never in the store.
    pub identity: crate::user_identity::UserIdentity,
    /// Games a call changed, for the forwarder to announce.
    edits: mpsc::UnboundedSender<Uuid>,
    events: broadcast::Sender<EngineEvent>,
    /// Read by every operation in progress; shutdown writes it.
    pub(crate) gate: Arc<RwLock<()>>,
    /// True once shutdown has begun.
    pub(crate) closing: AtomicBool,
    /// The same, for what is waiting on the network and has to give up.
    pub(crate) stopping: watch::Sender<bool>,
    /// True once shutdown has finished.
    pub(crate) closed: watch::Sender<bool>,
    pub(crate) forwarder: Mutex<Option<Forwarder>>,
    pub(crate) ipc: Mutex<Option<Ipc>>,
    pub(crate) ingest: Mutex<Option<Ingest>>,
    pub(crate) lock: Mutex<Option<EngineLock>>,
}

/// The engine of one data folder. Clones share it.
///
/// Every operation runs on its own task, so dropping the returned future never leaves it half
/// done. A host must call [`shutdown`](Self::shutdown) before dropping the last clone.
#[derive(Debug, Clone)]
pub struct LapisEngine {
    inner: Arc<Inner>,
}

impl LapisEngine {
    /// Takes the data folder's lock, recovers what an earlier engine left and loads the
    /// extensions.
    ///
    /// Opening runs on its own task, so dropping the returned future never cuts a recovery
    /// short; the engine it then opens is shut down again.
    pub async fn open(config: EngineConfig) -> Result<(Self, StartupReport)> {
        let opened = tokio::spawn(Self::assemble(config)).await??;
        Ok(opened.claim())
    }

    async fn assemble(config: EngineConfig) -> Result<Opened> {
        let events = broadcast::Sender::new(EVENT_BACKLOG);
        let (parts, report) = open(config, events.clone()).await?;
        let Parts {
            store,
            manager,
            sidecars,
            releases,
            suggesters,
            transfers,
            launcher,
            connectivity,
            data_dir,
            host,
            device_id,
            edits,
            forwarder,
            log,
            ipc,
            flush_delay,
            achievement_poll,
            lock,
            late,
            opened_merge,
            identity,
        } = parts;
        let ingested = events.subscribe();
        let inner = Arc::new(Inner {
            store,
            manager,
            sidecars,
            releases,
            suggesters,
            refreshes: Refreshes::default(),
            transfers,
            launcher,
            connectivity,
            p2p_available: AtomicBool::new(false),
            data_dir,
            host,
            device_id,
            sync: SyncConductor::default(),
            remotes: Remotes::default(),
            services: crate::services::Services::default(),
            log,
            artwork: Mutex::new(()),
            storage: crate::storage::StorageCache::default(),
            identity,
            edits,
            events,
            gate: Arc::default(),
            closing: AtomicBool::new(false),
            stopping: watch::Sender::new(false),
            closed: watch::Sender::new(false),
            forwarder: Mutex::new(Some(forwarder)),
            ipc: Mutex::default(),
            ingest: Mutex::default(),
            lock: Mutex::new(Some(lock)),
        });
        late.set(&inner);
        drop(blob_gc::start(
            Arc::downgrade(&inner),
            inner.stopping.subscribe(),
        ));
        crate::remote_open::load_all(&inner).await;
        drop(crate::sync_scheduler::start(
            Arc::downgrade(&inner),
            inner.stopping.subscribe(),
            inner.connectivity.subscribe(),
        ));
        let ingest = Ingest::start(ingested, &inner, achievement_poll);
        *inner.ingest.lock().unwrap_or_else(PoisonError::into_inner) = Some(ingest);
        if let Some(bound) = ipc {
            let serving = Ipc::start(bound, &inner, flush_delay);
            *inner.ipc.lock().unwrap_or_else(PoisonError::into_inner) = Some(serving);
        }
        if let Some(report) = opened_merge {
            crate::sync_effects::after_open(&inner, report);
        }
        Ok(Opened {
            engine: Self { inner },
            report,
            claimed: false,
        })
    }

    /// Events from now on. A receiver that falls far behind loses the oldest.
    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.inner.events.subscribe()
    }

    /// Refuses new operations, waits for those in progress, stops transfers and their
    /// sidecars, leaves games running and releases the data folder. [`EngineEvent::ShutDown`]
    /// is the last event.
    ///
    /// Can take as long as a running launch script. Safe to call more than once and from
    /// several tasks; it finishes even if the returned future is dropped.
    pub async fn shutdown(&self) {
        let mut closed = self.inner.closed.subscribe();
        if !self.inner.closing.swap(true, Ordering::SeqCst) {
            tokio::spawn(crate::engine_close::close(Arc::clone(&self.inner)));
        }
        // The sender lives as long as `self`, so this can't fail.
        let _ = closed.wait_for(|closed| *closed).await;
    }

    /// The engine around parts that a task of its own kept hold of.
    pub(crate) fn of(inner: Arc<Inner>) -> Self {
        Self { inner }
    }

    pub(crate) fn inner(&self) -> &Inner {
        &self.inner
    }

    #[cfg(test)]
    pub(crate) fn shared(&self) -> Arc<Inner> {
        Arc::clone(&self.inner)
    }

    /// Runs `work` on its own task, holding off shutdown until it is done.
    pub(crate) async fn run<T, F>(&self, work: impl FnOnce(Arc<Inner>) -> F) -> Result<T>
    where
        T: Send + 'static,
        F: Future<Output = Result<T>> + Send + 'static,
    {
        let permit = self.inner.enter()?;
        let work = work(Arc::clone(&self.inner));
        tokio::spawn(async move {
            let _permit = permit;
            work.await
        })
        .await?
    }

    /// [`run`](Self::run) for store and extension calls, which block.
    pub(crate) async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Inner) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.run(|inner| async move { crate::blocking_count::spawn(move || work(&inner)).await? })
            .await
    }
}

/// An open engine on its way to the caller of [`LapisEngine::open`]. Dropped unclaimed,
/// because that caller is gone, it shuts the engine down.
struct Opened {
    engine: LapisEngine,
    report: StartupReport,
    claimed: bool,
}

impl Opened {
    fn claim(mut self) -> (LapisEngine, StartupReport) {
        self.claimed = true;
        (self.engine.clone(), self.report.clone())
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // Outside a runtime there is nothing left that could be running for the engine.
        if !self.claimed
            && let Ok(runtime) = Handle::try_current()
        {
            let engine = self.engine.clone();
            runtime.spawn(async move { engine.shutdown().await });
        }
    }
}

impl Inner {
    pub(crate) fn publish(&self, event: EngineEvent) {
        // Nobody listening is fine.
        let _ = self.events.send(event);
    }

    /// Announces that a call added or edited a game.
    pub(crate) fn changed(&self, game_id: Uuid) {
        // The forwarder outlives every operation.
        let _ = self.edits.send(game_id);
    }

    pub(crate) fn enter(&self) -> Result<OwnedRwLockReadGuard<()>> {
        let permit = Arc::clone(&self.gate)
            .try_read_owned()
            .map_err(|_| EngineError::shutting_down())?;
        if self.closing.load(Ordering::SeqCst) {
            return Err(EngineError::shutting_down());
        }
        Ok(permit)
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
