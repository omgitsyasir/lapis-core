//! [`GameLauncher`]. One detached task owns each run from the claim to the clean-up, so a
//! caller that goes away never leaves it half done.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use lapis_domain::{CoreError, GameEntity};
use lapis_saves::{HostEnv, ResolveContext};
use lapis_store::{EngineLock, Store, StoreError};
use tokio::sync::{Mutex, oneshot};
use uuid::Uuid;

use crate::postexit::post_exit;
use crate::prelaunch::pre_launch;
use crate::scripts::run_hook;
use crate::{
    ExitSummary, Hook, LaunchError, LaunchFailure, LaunchNotice, LaunchRequest, ProcessRunner,
    RecoveryReport, Result, RunningProcess, liveness, recovery,
};

#[derive(Debug, Clone)]
pub struct LauncherConfig {
    pub device_id: String,
    pub host: HostEnv,
    /// For scripts without their own; 60 s is a sensible value.
    pub hook_timeout: Duration,
}

#[derive(Debug)]
pub(crate) struct Engine {
    pub store: Arc<Store>,
    pub runner: Arc<dyn ProcessRunner>,
    pub config: LauncherConfig,
    pub data_dir: PathBuf,
    /// Held while a config profile goes in or out, so two games can't swap the same file.
    pub profiles: Mutex<()>,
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
        self.blocking(move |e| Ok(lapis_saves::restore_profile(&e.data_dir, game_id)?))
            .await
    }

    pub(crate) fn snapshot_dir(&self) -> PathBuf {
        self.data_dir.join("save-snapshots")
    }
}

#[derive(Debug, Clone)]
pub struct GameLauncher {
    engine: Arc<Engine>,
}

/// A started game. Dropping it changes nothing about the run.
#[derive(Debug)]
pub struct LaunchHandle {
    /// `None` if the session couldn't be recorded.
    pub session_id: Option<Uuid>,
    pub pid: Option<u32>,
    pub notices: Vec<LaunchNotice>,
    done: oneshot::Receiver<ExitSummary>,
}

impl LaunchHandle {
    /// Waits for the game to exit and the clean-up after it.
    pub async fn wait(self) -> ExitSummary {
        self.done.await.unwrap_or_else(|_| ExitSummary {
            errors: vec!["the supervising task stopped".to_owned()],
            ..Default::default()
        })
    }
}

type Started = std::result::Result<LaunchHandle, LaunchFailure>;

/// A game that has been started.
pub(crate) struct Run {
    pub game: Arc<GameEntity>,
    pub context: ResolveContext,
    pub fingerprint: Option<String>,
    pub process: Box<dyn RunningProcess>,
    pub session_id: Option<Uuid>,
    pub started_at: DateTime<Utc>,
}

impl GameLauncher {
    /// Recovers what an earlier engine left behind, then is ready. Open one per `lock`, and
    /// keep the lock for as long as the launcher.
    pub async fn open(
        store: Arc<Store>,
        runner: Arc<dyn ProcessRunner>,
        config: LauncherConfig,
        lock: &EngineLock,
    ) -> Result<(Self, RecoveryReport)> {
        let engine = Arc::new(Engine {
            store,
            runner,
            config,
            data_dir: lock.data_dir().to_path_buf(),
            profiles: Mutex::new(()),
        });
        let report = engine
            .blocking(|e| recovery::recover(&e.store, &e.data_dir))
            .await?;
        Ok((Self { engine }, report))
    }

    /// Starts a game. Dropping the returned future does not cancel the launch.
    pub async fn launch(&self, request: LaunchRequest) -> Started {
        let (started, start) = oneshot::channel();
        tokio::spawn(lifecycle(Arc::clone(&self.engine), request, started));
        start.await.unwrap_or_else(|_| {
            Err(LaunchFailure {
                error: LaunchError::Interrupted,
                notices: Vec::new(),
            })
        })
    }
}

async fn lifecycle(engine: Arc<Engine>, request: LaunchRequest, started: oneshot::Sender<Started>) {
    let mut notices = Vec::new();
    match start(&engine, request, &mut notices).await {
        Err(error) => {
            // The caller may be gone; there is nothing left to undo.
            let _ = started.send(Err(LaunchFailure { error, notices }));
        }
        Ok(run) => {
            let (done, wait) = oneshot::channel();
            let _ = started.send(Ok(LaunchHandle {
                session_id: run.session_id,
                pid: run.process.id(),
                notices,
                done: wait,
            }));
            let summary = supervise(&engine, run).await;
            let _ = done.send(summary);
        }
    }
}

async fn start(
    engine: &Arc<Engine>,
    request: LaunchRequest,
    notices: &mut Vec<LaunchNotice>,
) -> Result<Run> {
    let game_id = request.game_id;
    // A refused claim returns at once: whatever holds the game must not be touched.
    let game = engine
        .blocking(move |e| {
            e.store
                .claim_running(game_id)
                .map_err(|error| claim_error(game_id, error))
        })
        .await?;
    let started = spawn(engine, Arc::new(game), request, notices).await;
    if started.is_err() {
        // A failed restore keeps its journal for the next launch or recovery to retry.
        let _ = engine.restore_profile(game_id).await;
        let _ = engine
            .blocking(move |e| Ok(e.store.release_running(game_id)?))
            .await;
    }
    started
}

async fn spawn(
    engine: &Arc<Engine>,
    game: Arc<GameEntity>,
    request: LaunchRequest,
    notices: &mut Vec<LaunchNotice>,
) -> Result<Run> {
    let prepared = pre_launch(engine, &game, request, notices).await?;
    let process = engine.runner.spawn(&prepared.command.spec)?;
    let started_at = Utc::now();
    let (game_id, pid) = (game.id, process.id());

    let recorded = engine
        .blocking(move |e| {
            let session = e
                .store
                .start_session(game_id, &e.config.device_id, started_at)?;
            let complete = pid.is_none_or(|pid| {
                let start = liveness::start_mark(pid);
                e.store.set_session_process(session.id, pid, start).is_ok()
            });
            Ok((session.id, complete))
        })
        .await;
    let (session_id, complete) = match recorded {
        Ok((id, complete)) => (Some(id), complete),
        Err(_) => (None, false),
    };
    if !complete {
        notices.push(LaunchNotice::SessionNotRecorded);
    }
    Ok(Run {
        game,
        context: prepared.context,
        fingerprint: prepared.fingerprint,
        process,
        session_id,
        started_at,
    })
}

async fn supervise(engine: &Arc<Engine>, mut run: Run) -> ExitSummary {
    let mut summary = ExitSummary::default();
    let game = Arc::clone(&run.game);
    let install_dir = run.context.install_dir.clone();

    let exit = async {
        let exit = run.process.wait().await;
        (exit, Utc::now())
    };
    let hook = async {
        match &game.scripts.post_launch {
            Some(script) => run_hook(
                engine.runner.as_ref(),
                Hook::PostLaunch,
                script,
                &install_dir,
                engine.config.hook_timeout,
            )
            .await
            .err(),
            None => None,
        }
    };
    let ((exit, ended_at), hook_error) = tokio::join!(exit, hook);

    match exit {
        Ok(code) => summary.exit_code = code,
        Err(error) => summary
            .errors
            .push(format!("waiting for the game: {error}")),
    }
    if let Some(error) = hook_error {
        summary.notices.push(LaunchNotice::ScriptFailed {
            hook: Hook::PostLaunch,
            reason: error.to_string(),
        });
    }
    post_exit(engine, run, ended_at, &mut summary).await;
    summary
}

fn claim_error(game_id: Uuid, error: StoreError) -> LaunchError {
    match error {
        StoreError::AlreadyRunning(id) => LaunchError::AlreadyRunning(id),
        StoreError::Domain(CoreError::InvalidStateTransition { .. }) => {
            LaunchError::NotInstalled(game_id)
        }
        other => other.into(),
    }
}

#[cfg(test)]
#[path = "launcher_tests.rs"]
mod tests;
