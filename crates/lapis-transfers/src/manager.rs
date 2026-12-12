//! [`TransferManager`]: what clients call.

use std::sync::Arc;

use chrono::Utc;
use lapis_domain::{TransferJob, TransferState};
use lapis_store::{EngineLock, Enqueued, Store};
use tokio::sync::{Mutex, Semaphore, broadcast};
use uuid::Uuid;

use crate::commit::{self, Folders};
use crate::discard::{discard_files, refuse_half_applied};
use crate::events::Events;
use crate::registry::{Asked, Phase, Registry, Signal, ended};
use crate::request::{TransferConfig, TransferRequest, new_records};
use crate::source::ProviderSource;
use crate::worker::{self, Engine, revert};
use crate::{ManagerError, RecoveryReport, Result, TransferEvent, paths, recovery};

#[derive(Debug)]
pub struct TransferManager {
    engine: Arc<Engine>,
    /// Held while deciding what to do with a job that has no task.
    control: Mutex<()>,
}

impl TransferManager {
    /// Recovers what the last run left, before anything can be enqueued.
    ///
    /// `providers` is asked again every time, so what it offers may change while running.
    pub async fn open(
        store: Arc<Store>,
        providers: Arc<dyn ProviderSource>,
        config: TransferConfig,
        _lock: &EngineLock,
    ) -> Result<(Self, RecoveryReport)> {
        let recovering = Arc::clone(&store);
        let report = tokio::task::spawn_blocking(move || recovery::recover(&recovering)).await??;
        let engine = Engine {
            store,
            providers,
            slots: Arc::new(Semaphore::new(config.max_concurrent.max(1))),
            config,
            registry: Registry::default(),
            events: Events::new(),
        };
        let manager = Self {
            engine: Arc::new(engine),
            control: Mutex::new(()),
        };
        Ok((manager, report))
    }

    /// Persists the job and its game record, then starts it.
    pub async fn enqueue(&self, request: TransferRequest) -> Result<Enqueued> {
        if self.engine.provider(&request.driver_key).await?.is_none() {
            return Err(ManagerError::UnknownProvider(request.driver_key));
        }
        paths::validate(&request.destination)?;
        let _control = self.control.lock().await;
        self.check_open()?;

        let (game, job) = new_records(request);
        let enqueued = self
            .engine
            .blocking(move |store| {
                let destination = Folders::of(&job).destination;
                refuse_half_applied(store, &destination, Some(&game.canonical_id), None)?;
                let record = store.game_by_canonical_id(&game.canonical_id)?;
                let install_dir = record.as_ref().and_then(|g| g.install_dir.as_deref());
                paths::check_replaceable(&destination, install_dir)?;
                Ok(store.enqueue_transfer(&game, job)?)
            })
            .await?;
        if let Enqueued::Created(job) = &enqueued {
            self.engine.events.changed(job);
            self.start(job.id, Phase::Waiting);
        }
        Ok(enqueued)
    }

    /// Stops the job but keeps its files and its place; allowed until they are verified.
    pub async fn pause(&self, id: Uuid) -> Result<TransferJob> {
        loop {
            let control = self.control.lock().await;
            let pausable = |p| matches!(p, Phase::Waiting | Phase::Downloading);
            match self.engine.registry.ask(id, Signal::Pause, pausable) {
                Asked::Refused => return Err(ManagerError::NotPausable(id)),
                Asked::Signalled(mut stopped) => {
                    drop(control);
                    // An error means the task ended; the job then says how.
                    let _ = stopped.wait_for(|s| *s).await;
                    return self.engine.load(id).await;
                }
                Asked::Busy(done) => {
                    drop(control);
                    ended(done).await;
                }
                Asked::Idle => {
                    let job = self.engine.load(id).await?;
                    return match job.state {
                        TransferState::Paused => Ok(job),
                        _ => Err(ManagerError::NotPausable(id)),
                    };
                }
            }
        }
    }

    /// Continues a paused, cancelled, interrupted or retryable job.
    pub async fn resume(&self, id: Uuid) -> Result<TransferJob> {
        loop {
            let control = self.control.lock().await;
            self.check_open()?;
            if let Some(done) = self.engine.registry.done(id) {
                let job = self.engine.load(id).await?;
                if !matches!(job.state, TransferState::Queued | TransferState::Running) {
                    drop(control);
                    ended(done).await;
                    continue;
                }
            }
            let job = self
                .engine
                .blocking(move |store| {
                    if let Some(job) = store.transfer(id)? {
                        let destination = Folders::of(&job).destination;
                        let game = job.canonical_id.as_ref();
                        refuse_half_applied(store, &destination, game, Some(id))?;
                        paths::validate(&destination)?;
                        commit::release_unswapped(store, id)?;
                    }
                    Ok(store.resume_transfer(id, Utc::now())?)
                })
                .await?;
            self.engine.events.changed(&job);
            // A half-applied install can only go forward, so it starts past stopping.
            let phase = match job.pending_commit {
                Some(_) => Phase::Committing,
                None => Phase::Waiting,
            };
            self.start(id, phase);
            return Ok(job);
        }
    }

    /// Stops the job and puts the game back; the staged files stay for a resume.
    pub async fn cancel(&self, id: Uuid) -> Result<TransferJob> {
        loop {
            let control = self.control.lock().await;
            let cancellable = |p| p != Phase::Committing;
            match self.engine.registry.ask(id, Signal::Cancel, cancellable) {
                Asked::Refused => return Err(ManagerError::TooLateToCancel(id)),
                Asked::Signalled(mut stopped) => {
                    drop(control);
                    let _ = stopped.wait_for(|s| *s).await;
                    return self.engine.load(id).await;
                }
                Asked::Busy(done) => {
                    drop(control);
                    ended(done).await;
                }
                Asked::Idle => {
                    let job = self.engine.load(id).await?;
                    return match job.state {
                        TransferState::Cancelled => Ok(job),
                        TransferState::Completed => Err(ManagerError::TooLateToCancel(id)),
                        _ if job.pending_commit.is_some() => Err(ManagerError::TooLateToCancel(id)),
                        _ => self.cancel_idle(job).await,
                    };
                }
            }
        }
    }

    /// Removes the job, its staged files and a record it created. A finished install stays.
    pub async fn discard(&self, id: Uuid) -> Result<()> {
        let _control = loop {
            let control = self.control.lock().await;
            let cancellable = |p| p != Phase::Committing;
            let done = match self.engine.registry.ask(id, Signal::Cancel, cancellable) {
                Asked::Idle => break control,
                Asked::Busy(done) => Some(done),
                Asked::Refused => self.engine.registry.done(id),
                Asked::Signalled(_) => None,
            };
            drop(control);
            if let Some(done) = done {
                ended(done).await;
            }
        };

        let mut job = self.engine.load(id).await?;
        if job.state == TransferState::Completed {
            self.engine
                .blocking(move |store| Ok(store.delete_transfer(id)?))
                .await?;
        } else {
            if job.state.is_active() {
                job = self.cancel_idle(job).await?;
            }
            self.engine
                .blocking(move |store| discard_files(store, job))
                .await?;
        }
        self.engine.events.removed(id);
        Ok(())
    }

    pub async fn job(&self, id: Uuid) -> Result<Option<TransferJob>> {
        self.engine.find(id).await
    }

    /// The newest first.
    pub async fn jobs(&self, limit: u32) -> Result<Vec<TransferJob>> {
        self.engine
            .blocking(move |store| Ok(store.transfers(None, limit)?))
            .await
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TransferEvent> {
        self.engine.events.subscribe()
    }

    /// Returns the job once it has no task: finished, failed or stopped.
    pub async fn wait(&self, id: Uuid) -> Result<TransferJob> {
        if let Some(done) = self.engine.registry.done(id) {
            ended(done).await;
        }
        self.engine.load(id).await
    }

    /// Interrupts every task and waits for it; a running commit finishes first.
    pub async fn shutdown(&self) {
        let tasks = {
            let _control = self.control.lock().await;
            self.engine.registry.close()
        };
        for done in tasks {
            ended(done).await;
        }
    }

    fn check_open(&self) -> Result<()> {
        if self.engine.registry.is_closed() {
            return Err(ManagerError::ShuttingDown);
        }
        Ok(())
    }

    fn start(&self, id: Uuid, phase: Phase) {
        if let Some(ticket) = self.engine.registry.register(id, phase) {
            worker::spawn(Arc::clone(&self.engine), id, ticket);
        }
    }

    /// Cancels a job that has no task. Only an active one still holds its game.
    async fn cancel_idle(&self, mut job: TransferJob) -> Result<TransferJob> {
        let game = job.state.is_active().then(|| revert(&job));
        job.transition_to(TransferState::Cancelled, Utc::now())?;
        self.engine.save(&job, game).await?;
        Ok(job)
    }
}

#[cfg(test)]
#[path = "manager_tests.rs"]
mod tests;
