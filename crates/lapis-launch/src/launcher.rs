//! [`GameLauncher`]. One detached task owns each run from the claim to the clean-up, so a
//! caller that goes away never leaves it half done.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use lapis_domain::{CoreError, GameEntity};
use lapis_saves::{HostEnv, ResolveContext};
use lapis_store::{EngineLock, Store, StoreError};
use tokio::sync::{Mutex, OwnedMutexGuard, broadcast, mpsc, oneshot, watch};
use uuid::Uuid;

use crate::companion::{self, CompanionSource};
use crate::control::{LiveProcess, Permit};
use crate::ipc::hand_out_token;
use crate::postexit::{RunRecord, run_record_key};
use crate::prelaunch::pre_launch;
use crate::script_file::clear_stale;
use crate::script_plan::ScriptPlan;
pub(crate) use crate::state::Engine;
use crate::supervise::supervise;
use crate::{
    ExitSummary, LaunchError, LaunchEvent, LaunchFailure, LaunchNotice, LaunchRequest,
    OverlayApplier, ProcessRunner, RecoveryReport, Result, RunningProcess, liveness, orphans,
    recovery,
};

/// Events a slow receiver may fall behind by.
const EVENT_BACKLOG: usize = 64;

#[derive(Debug, Clone)]
pub struct LauncherConfig {
    pub device_id: String,
    pub host: HostEnv,
    /// For scripts without their own; 60 s is a sensible value.
    pub hook_timeout: Duration,
    /// How often games an earlier engine started are checked on; 2 s is sensible.
    pub orphan_poll: Duration,
    /// How often a running game is noted as seen, which bounds what a later engine can get
    /// wrong about one that ended meanwhile; 60 s is sensible.
    pub heartbeat: Duration,
    /// Where games reach the host's IPC. When set, a native run is told it, along with a
    /// token of its own.
    pub ipc_endpoint: Option<String>,
    /// What runs beside each game that has a token; `None` for nothing.
    pub companions: Option<Arc<dyn CompanionSource>>,
    /// How long a companion has to exit by itself once its run has ended; 5 s is sensible.
    pub companion_grace: Duration,
    /// Runs the executable processor's tools; `None` is the game runner.
    pub tool_runner: Option<Arc<dyn ProcessRunner>>,
}

#[derive(Debug, Clone)]
pub struct GameLauncher {
    pub(crate) engine: Arc<Engine>,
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
type Recording = OwnedMutexGuard<()>;

/// A game that has been started.
pub(crate) struct Run {
    pub game: Arc<GameEntity>,
    pub context: ResolveContext,
    pub fingerprint: Option<String>,
    pub process: Box<dyn RunningProcess>,
    pub session_id: Option<Uuid>,
    pub started_at: DateTime<Utc>,
    pub scripts: ScriptPlan,
}

impl GameLauncher {
    /// Recovers what an earlier engine left behind, then is ready. Open one per `lock`, and
    /// keep the lock for as long as the launcher.
    pub async fn open(
        store: Arc<Store>,
        runner: Arc<dyn ProcessRunner>,
        overlays: Arc<dyn OverlayApplier>,
        config: LauncherConfig,
        lock: &EngineLock,
    ) -> Result<(Self, RecoveryReport)> {
        let engine = Arc::new(Engine {
            store,
            tool_runner: config
                .tool_runner
                .clone()
                .unwrap_or_else(|| Arc::clone(&runner)),
            runner,
            overlays,
            config,
            data_dir: lock.data_dir().to_path_buf(),
            profiles: Mutex::new(()),
            live: std::sync::Mutex::default(),
            watchers: std::sync::Mutex::default(),
            events: broadcast::Sender::new(EVENT_BACKLOG),
            gate: Arc::default(),
            closing: watch::Sender::new(false),
            suspension: Arc::default(),
            saving: Mutex::default(),
            tokens: std::sync::Mutex::default(),
            processing: std::sync::Mutex::default(),
        });
        clear_stale(&engine.data_dir);
        crate::processor::clear_stale_runs(&engine.data_dir);
        let report = engine
            .blocking(|e| {
                recovery::recover(&e.store, e.runner.as_ref(), &e.data_dir, &e.config.host)
            })
            .await?;
        for &game_id in &report.still_running {
            let permit = engine.enter()?;
            let (forget, forgetting) = mpsc::unbounded_channel();
            engine.watchers().insert(game_id, forget);
            let engine = Arc::clone(&engine);
            tokio::spawn(orphans::watch(engine, game_id, forgetting, permit));
        }
        Ok((Self { engine }, report))
    }

    /// Starts a game. Dropping the returned future does not cancel the launch.
    pub async fn launch(&self, request: LaunchRequest) -> Started {
        let failed = |error| LaunchFailure {
            error,
            notices: Vec::new(),
        };
        let permit = self.engine.enter().map_err(failed)?;
        let (started, start) = oneshot::channel();
        let engine = Arc::clone(&self.engine);
        tokio::spawn(lifecycle(engine, request, started, permit));
        start
            .await
            .unwrap_or_else(|_| Err(failed(LaunchError::Interrupted)))
    }
}

async fn lifecycle(
    engine: Arc<Engine>,
    request: LaunchRequest,
    started: oneshot::Sender<Started>,
    _permit: Permit,
) {
    let mut notices = Vec::new();
    match start(&engine, request, &mut notices).await {
        Err(error) => {
            // The caller may be gone; there is nothing left to undo.
            let _ = started.send(Err(LaunchFailure { error, notices }));
        }
        Ok((run, recording)) => {
            engine.emit(LaunchEvent::Started {
                game_id: run.game.id,
                session_id: run.session_id,
                pid: run.process.id(),
            });
            drop(recording);
            let (done, wait) = oneshot::channel();
            let _ = started.send(Ok(LaunchHandle {
                session_id: run.session_id,
                pid: run.process.id(),
                notices,
                done: wait,
            }));
            let mut companion = companion::start(&engine, run.game.id);
            let summary = supervise(&engine, run, &mut companion).await;
            let _ = done.send(summary);
            // Waited for after the answer, so that only shutdown waits for it.
            if let Some(companion) = companion {
                companion.finish().await;
            }
        }
    }
}

async fn start(
    engine: &Arc<Engine>,
    request: LaunchRequest,
    notices: &mut Vec<LaunchNotice>,
) -> Result<(Run, Recording)> {
    let game_id = request.game_id;
    // A refused claim returns at once: whatever holds the game must not be touched.
    let game = engine
        .blocking(move |e| {
            let game = e
                .store
                .claim_running(game_id)
                .map_err(|error| claim_error(game_id, error))?;
            e.live().insert(game_id, None);
            Ok(game)
        })
        .await?;
    let started = spawn(engine, Arc::new(game), request, notices).await;
    if started.is_err() {
        // A failed strip keeps its marker and a failed restore its journal, for the next
        // launch or recovery to retry.
        engine.undo_swaps(game_id).await;
        engine.tokens().remove(&game_id);
        let _ = engine
            .blocking(move |e| {
                e.live().remove(&game_id);
                Ok(e.store.release_running(game_id)?)
            })
            .await;
    }
    started
}

async fn spawn(
    engine: &Arc<Engine>,
    game: Arc<GameEntity>,
    request: LaunchRequest,
    notices: &mut Vec<LaunchNotice>,
) -> Result<(Run, Recording)> {
    let mut prepared = pre_launch(engine, &game, request, notices).await?;
    let ipc_token = hand_out_token(engine, game.id, &mut prepared.command).await;
    let process = engine.runner.spawn(&prepared.command.spec)?;
    let started_at = Utc::now();
    let (game_id, pid) = (game.id, process.id());

    let context = prepared.context;
    let record = RunRecord {
        session_id: Uuid::nil(),
        runtime: context.runtime,
        prefix: context.prefix.clone(),
        fingerprint: prepared.fingerprint.clone(),
        users: context.users.clone(),
        ipc_token,
    };

    // Until `Started` is out, so the game can't be suspended before it.
    let recording = Arc::clone(&engine.suspension).lock_owned().await;
    let recorded = engine
        .blocking(move |e| {
            let mark = pid.and_then(liveness::start_mark);
            e.live().insert(game_id, Some(LiveProcess { pid, mark }));
            let session = e
                .store
                .start_session(game_id, &e.config.device_id, started_at)?;
            let complete =
                pid.is_none_or(|pid| e.store.set_session_process(session.id, pid, mark).is_ok());
            let record = RunRecord {
                session_id: session.id,
                ..record
            };
            // Without it a later engine only misses the save snapshot, and says so.
            let _ = e.store.set_setting(&run_record_key(game_id), &record);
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
    let run = Run {
        game,
        context,
        fingerprint: prepared.fingerprint,
        process,
        session_id,
        started_at,
        scripts: prepared.scripts,
    };
    Ok((run, recording))
}

pub(crate) fn claim_error(game_id: Uuid, error: StoreError) -> LaunchError {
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
