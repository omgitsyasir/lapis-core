//! One task per active job, and while it lives the only writer of that job.

use std::sync::Arc;

use chrono::Utc;
use lapis_domain::{GameState, TransferError, TransferJob, TransferState};
use lapis_store::{GameSettle, Store};
use tokio::sync::{Semaphore, watch};
use uuid::Uuid;

use crate::events::Events;
use crate::provider::AcquisitionProvider;
use crate::registry::{Handle, Phase, Registry, Signal, Ticket};
use crate::source::ProviderSource;
use crate::{ManagerError, Result, TransferConfig, commit, download, finalize};

/// What the manager and its tasks share.
#[derive(Debug)]
pub(crate) struct Engine {
    pub store: Arc<Store>,
    pub providers: Arc<dyn ProviderSource>,
    pub config: TransferConfig,
    pub registry: Registry,
    pub slots: Arc<Semaphore>,
    pub events: Events,
}

impl Engine {
    /// Runs blocking store or file work off the async threads.
    pub async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Store) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let store = Arc::clone(&self.store);
        tokio::task::spawn_blocking(move || work(&store)).await?
    }

    /// Looked up afresh, so a provider switched on or off is noticed.
    pub async fn provider(&self, key: &str) -> Result<Option<Arc<dyn AcquisitionProvider>>> {
        let providers = Arc::clone(&self.providers);
        let key = key.to_owned();
        Ok(tokio::task::spawn_blocking(move || providers.find(&key)).await?)
    }

    pub async fn find(&self, id: Uuid) -> Result<Option<TransferJob>> {
        self.blocking(move |store| Ok(store.transfer(id)?)).await
    }

    pub async fn load(&self, id: Uuid) -> Result<TransferJob> {
        self.find(id).await?.ok_or(ManagerError::NotFound(id))
    }

    /// Persists the job, with its game's state when given, and announces it.
    pub async fn save(&self, job: &TransferJob, game: Option<GameSettle>) -> Result<()> {
        let written = job.clone();
        self.blocking(move |store| Ok(store.settle_transfer(&written, game.as_ref())?))
            .await?;
        self.events.changed(job);
        Ok(())
    }
}

pub(crate) fn settle(state: GameState, detail: Option<&str>) -> GameSettle {
    GameSettle {
        state,
        detail: detail.map(str::to_owned),
        clear_overlay: false,
    }
}

/// The game goes back to where it was before the transfer.
pub(crate) fn revert(job: &TransferJob) -> GameSettle {
    settle(job.previous_game_state.unwrap_or(GameState::Catalog), None)
}

/// Resolves once the task has been asked to stop.
pub(crate) async fn signalled(signal: &mut watch::Receiver<Signal>) {
    // The sender lives in the entry, which only this task removes.
    let _ = signal.wait_for(|s| *s != Signal::None).await;
}

pub(crate) fn spawn(engine: Arc<Engine>, id: Uuid, ticket: Ticket) {
    tokio::spawn(async move {
        let (mut handle, done) = engine.registry.attach(ticket);
        if let Err(error) = run(&engine, &mut handle, id).await {
            give_up(&engine, id, &error).await;
        }
        // The entry goes first, so a waiter never finds a finished task still listed.
        drop(handle);
        drop(done);
    });
}

async fn run(engine: &Engine, handle: &mut Handle<'_>, id: Uuid) -> Result<()> {
    let mut job = engine.load(id).await?;

    if job.pending_commit.is_some() {
        start(engine, &mut job).await?;
        let mut resumed = job.clone();
        let (swapped, resumed) = engine
            .blocking(move |store| {
                let swapped = commit::resume(store, &mut resumed)?;
                Ok((swapped, resumed))
            })
            .await?;
        job = resumed;
        if swapped != commit::Resumed::NotSwapped {
            return committed(engine, &job).await;
        }
    }

    let _slot = tokio::select! {
        slot = Arc::clone(&engine.slots).acquire_owned() => slot.ok(),
        () = signalled(&mut handle.signal) => None,
    };
    if let Err(signal) = handle.advance(Phase::Downloading) {
        return stop(engine, handle, &mut job, signal).await;
    }
    start(engine, &mut job).await?;
    if !download::run(engine, handle, &mut job).await? {
        return Ok(());
    }
    if let Err(signal) = handle.advance(Phase::Finalizing) {
        return stop(engine, handle, &mut job, signal).await;
    }
    let Some(verified) = finalize::run(engine, handle, &mut job).await? else {
        return Ok(());
    };
    if let Err(signal) = handle.advance(Phase::Committing) {
        return stop(engine, handle, &mut job, signal).await;
    }
    let job = engine
        .blocking(move |store| {
            commit::run(store, &mut job, verified)?;
            Ok(job)
        })
        .await?;
    committed(engine, &job).await
}

async fn start(engine: &Engine, job: &mut TransferJob) -> Result<()> {
    job.transition_to(TransferState::Running, Utc::now())?;
    engine
        .save(job, Some(settle(GameState::Transferring, None)))
        .await
}

async fn committed(engine: &Engine, job: &TransferJob) -> Result<()> {
    engine.events.changed(job);
    if job.state == TransferState::Completed {
        let keep = engine.config.keep_completed;
        engine
            .blocking(move |store| Ok(store.prune_completed_transfers(keep)?))
            .await?;
    }
    Ok(())
}

/// Persists a pause, cancel or shutdown and tells whoever asked.
pub(crate) async fn stop(
    engine: &Engine,
    handle: &Handle<'_>,
    job: &mut TransferJob,
    signal: Signal,
) -> Result<()> {
    let (to, game) = match signal {
        Signal::Pause => (
            TransferState::Paused,
            settle(GameState::Queued, Some("Paused")),
        ),
        Signal::Cancel => (TransferState::Cancelled, revert(job)),
        Signal::Shutdown | Signal::None => (TransferState::Interrupted, revert(job)),
    };
    job.transition_to(to, Utc::now())?;
    job.bytes_per_second = None;
    engine.save(job, Some(game)).await?;
    handle.stopped.send_replace(true);
    Ok(())
}

pub(crate) fn failure(code: &str, message: impl ToString, retryable: bool) -> TransferError {
    TransferError {
        code: code.to_owned(),
        message: message.to_string(),
        retryable,
        action: None,
    }
}

/// Marks the job failed, unless it was asked to stop first. `download_again` makes a retry
/// run the provider again.
pub(crate) async fn fail(
    engine: &Engine,
    handle: &Handle<'_>,
    job: &mut TransferJob,
    error: TransferError,
    download_again: bool,
) -> Result<()> {
    if let Err(signal) = handle.close() {
        return stop(engine, handle, job, signal).await;
    }
    if download_again {
        reset_steps(job);
    }
    job.error = Some(error);
    job.bytes_per_second = None;
    job.transition_to(TransferState::Failed, Utc::now())?;
    engine.save(job, Some(revert(job))).await
}

pub(crate) fn reset_steps(job: &mut TransferJob) {
    for step in &mut job.steps {
        step.state = TransferState::Queued;
        step.progress = None;
    }
}

/// Something in the engine itself failed. Records that, as far as the store still allows.
async fn give_up(engine: &Engine, id: Uuid, error: &ManagerError) {
    let Ok(mut job) = engine.load(id).await else {
        return;
    };
    if !job.state.is_active() {
        return;
    }
    job.error = Some(failure("engine.error", error, true));
    if job.transition_to(TransferState::Failed, Utc::now()).is_ok() {
        let game = if job.pending_commit.is_some() {
            settle(GameState::Broken, Some(commit::HALF_APPLIED))
        } else {
            revert(&job)
        };
        // Nothing is left to do if this fails too: startup recovery picks the job up.
        let _ = engine.save(&job, Some(game)).await;
    }
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
