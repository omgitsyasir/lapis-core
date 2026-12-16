//! What the launcher's tasks share.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, MutexGuard, PoisonError};

use lapis_store::Store;
use tokio::sync::{Mutex, RwLock, broadcast, watch};
use uuid::Uuid;

use crate::control::Live;
use crate::forget::ForgetSender;
use crate::run_attributes::LiveRun;
use crate::{
    IpcToken, LaunchEvent, LauncherConfig, OverlayApplier, ProcessRunner, Result, overlays,
};

#[derive(Debug)]
pub(crate) struct Engine {
    pub store: Arc<Store>,
    pub runner: Arc<dyn ProcessRunner>,
    /// Runs the executable processor's tools: the game runner unless the config names one.
    pub tool_runner: Arc<dyn ProcessRunner>,
    pub overlays: Arc<dyn OverlayApplier>,
    pub config: LauncherConfig,
    pub data_dir: PathBuf,
    /// Held while a config profile goes in or out, so two games can't swap the same file.
    pub profiles: Mutex<()>,
    pub live: std::sync::Mutex<Live>,
    /// How to ask the watcher of an orphaned game to forget it, by game.
    pub watchers: std::sync::Mutex<BTreeMap<Uuid, ForgetSender>>,
    pub events: broadcast::Sender<LaunchEvent>,
    /// Read by every task that may touch the store; shutdown writes it.
    pub gate: Arc<RwLock<()>>,
    /// True once shutdown has begun.
    pub closing: watch::Sender<bool>,
    /// Held while a game is frozen or thawed, and while a run is recorded or ended.
    pub suspension: Arc<Mutex<()>>,
    /// Held while saves are snapshotted during or after a run, so a flush and the exit
    /// don't record over each other.
    pub saving: Mutex<()>,
    /// The IPC token of each run this launcher knows; `None` once it is refused.
    pub tokens: std::sync::Mutex<BTreeMap<Uuid, Option<IpcToken>>>,
    /// The live runs: id and attributes. Held while a change is applied and announced.
    pub runs: std::sync::Mutex<BTreeMap<Uuid, LiveRun>>,
    /// One lock per game: a launch, an automatic run and a rerun of its processor queue up.
    pub processing: std::sync::Mutex<BTreeMap<Uuid, Arc<Mutex<()>>>>,
}

impl Engine {
    /// Runs blocking store, filesystem and save calls off the async threads.
    pub(crate) async fn blocking<T: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce(&Engine) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let engine = Arc::clone(self);
        tokio::task::spawn_blocking(move || work(&engine)).await?
    }

    pub(crate) async fn restore_profile(self: &Arc<Self>, game_id: Uuid) -> Result<bool> {
        let _guard = self.profiles.lock().await;
        self.blocking(move |e| {
            let restored = lapis_saves::restore_profile(&e.data_dir, game_id)?;
            if restored {
                // The edits the session wrote back become `configProfile` ops. Never a reason
                // to fail the restore: the next open publishes them.
                let _ = lapis_saves::publish_profiles(&e.store, &e.data_dir, game_id);
            }
            Ok(restored)
        })
        .await
    }

    /// See [`overlays::strip`].
    pub(crate) async fn strip_overlays(self: &Arc<Self>, game_id: Uuid) -> Result<bool> {
        self.blocking(move |e| overlays::strip(&e.store, game_id))
            .await
    }

    /// Takes the overlays off and then restores the config, as far as that goes. While the
    /// strip fails the config stays swapped: an overlay may be over one of its files, and a
    /// restore would keep the overlay's content as the profile's.
    pub(crate) async fn undo_swaps(self: &Arc<Self>, game_id: Uuid) {
        if self.strip_overlays(game_id).await.is_ok() {
            let _ = self.restore_profile(game_id).await;
        }
    }

    pub(crate) fn snapshot_dir(&self) -> PathBuf {
        self.data_dir.join("save-snapshots")
    }

    pub(crate) fn tokens(&self) -> MutexGuard<'_, BTreeMap<Uuid, Option<IpcToken>>> {
        // Every change is a single insert or remove, so a poisoned map is still sound.
        self.tokens.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn watchers(&self) -> MutexGuard<'_, BTreeMap<Uuid, ForgetSender>> {
        // Every change is a single insert, so a poisoned map is still sound.
        self.watchers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
