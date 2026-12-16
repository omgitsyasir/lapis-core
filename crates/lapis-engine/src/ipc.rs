//! What running games ask of the engine over the local IPC, each bound to its own run.

use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use lapis_rpc::types::{
    AchievementUnlockedParams as Reported, AchievementUnlockedResult, TOO_MANY_ACHIEVEMENTS,
    normalize_platform,
};
use lapis_rpc::{
    Admitted, Bound, ClientMessage, HandlerFuture, IpcServer, Notification, Refusal, Reply,
    RunHandler, Token,
};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::engine::Inner;
use crate::ipc_attributes::set_run_attribute;
use crate::ipc_identity::identify;
use crate::ipc_query::{achievement_summary, session_info};
use crate::ipc_runs::Runs;
use crate::ipc_stats::stats_updated;
use crate::ipc_sync::SyncNotifier;
use crate::{AchievementReport, EngineError, LapisEngine, ipc_pump};

/// The longest api name worth remembering; a longer one is refused anyway.
const MAX_API_NAME_BYTES: usize = 256;

/// The serving IPC of an engine.
#[derive(Debug)]
pub(crate) struct Ipc {
    server: Arc<IpcServer>,
    runs: Arc<Runs>,
    pump: JoinHandle<()>,
}

impl Ipc {
    pub(crate) fn start(bound: Bound, inner: &Arc<Inner>, flush_delay: Duration) -> Self {
        let runs = Arc::new(Runs::new(flush_delay));
        // Subscribed before anything is served, so nothing a game does is missed.
        let events = LapisEngine::of(Arc::clone(inner)).subscribe();
        let sync = Arc::new(OnceLock::new());
        let handler = Handler {
            inner: Arc::downgrade(inner),
            runs: Arc::clone(&runs),
            sync: Arc::clone(&sync),
        };
        let server = Arc::new(bound.serve(Arc::new(handler)));
        // The notifier needs the server, which needs the handler: the handler finds it here.
        let notifier = SyncNotifier::new(Arc::clone(&server), Arc::downgrade(inner));
        let _ = sync.set(Arc::clone(&notifier));
        let pump = ipc_pump::pump(
            events,
            Arc::downgrade(inner),
            Arc::clone(&server),
            Arc::clone(&runs),
            notifier,
        );
        Self {
            server,
            runs,
            pump: tokio::spawn(pump),
        }
    }

    /// Ends every connection, drops pending flushes and releases the endpoint.
    pub(crate) async fn stop(self) {
        self.pump.abort();
        self.server.shutdown().await;
        self.runs.clear();
    }
}

#[derive(Debug)]
struct Handler {
    inner: Weak<Inner>,
    runs: Arc<Runs>,
    /// Set once the server is up.
    sync: Arc<OnceLock<Arc<SyncNotifier>>>,
}

impl RunHandler for Handler {
    fn hello<'a>(&'a self, token: &'a Token) -> HandlerFuture<'a, Option<Admitted>> {
        Box::pin(async move {
            let inner = self.inner.upgrade()?;
            let game_id = inner
                .launcher
                .ipc_run(token.expose())
                .await
                .ok()
                .flatten()?;
            // A game that can't be read now still talks, without a platform.
            let engine = LapisEngine::of(inner);
            let game = engine.blocking(move |inner| Ok(inner.store.game(game_id)?));
            let game = game.await.ok().flatten();
            let platform = game.and_then(|game| normalize_platform(game.canonical_id.namespace()));
            Some(Admitted { game_id, platform })
        })
    }

    /// The run's sync states that are not `synced`, so that a companion that connects in the
    /// middle of a pass sees it.
    fn opening(&self, game_id: Uuid, _token: &Token) -> Vec<Notification> {
        self.sync
            .get()
            .map_or_else(Vec::new, |sync| sync.opening(game_id))
    }

    fn handle<'a>(
        &'a self,
        game_id: Uuid,
        token: &'a Token,
        message: ClientMessage,
    ) -> HandlerFuture<'a, Result<Reply, Refusal>> {
        Box::pin(self.carry_out(game_id, token, message))
    }
}

/// An engine error as a game is told it: its code alone.
fn refusal(error: impl Into<EngineError>) -> Refusal {
    Refusal::new(error.into().code)
}

impl Handler {
    async fn carry_out(
        &self,
        game_id: Uuid,
        token: &Token,
        message: ClientMessage,
    ) -> Result<Reply, Refusal> {
        let Some(inner) = self.inner.upgrade() else {
            return Err(refusal(EngineError::shutting_down()));
        };
        // The run may have ended since the connection said hello.
        let run = inner.launcher.ipc_run(token.expose()).await;
        if run.map_err(refusal)? != Some(game_id) {
            return Err(Refusal::RUN_OVER);
        }
        let engine = LapisEngine::of(Arc::clone(&inner));
        match message {
            // The connection refuses a second one itself.
            ClientMessage::Hello { .. } => Err(Refusal::INVALID_PARAMS),
            ClientMessage::UserIdentity(identity) => {
                identify(&engine, &self.runs, game_id, token, identity).await?;
                Ok(Reply::Empty)
            }
            ClientMessage::AchievementUnlocked(report) => {
                self.unlock(&engine, game_id, token, report).await
            }
            ClientMessage::RichPresence(presence) => {
                self.runs.presence(&self.inner, game_id, token, presence);
                Ok(Reply::Empty)
            }
            ClientMessage::SaveFlush(_) => {
                self.runs.request_flush(&self.inner, game_id, token);
                Ok(Reply::Scheduled)
            }
            ClientMessage::SuspendRequest(_) => {
                engine.suspend_game(game_id).await.map_err(refusal)?;
                Ok(Reply::Empty)
            }
            ClientMessage::StatsUpdated(stats) => {
                stats_updated(&self.runs, &inner, game_id, token, stats).await?;
                Ok(Reply::Empty)
            }
            ClientMessage::SessionInfo => session_info(&engine, game_id).await,
            ClientMessage::AchievementSummary => achievement_summary(&engine, game_id).await,
            ClientMessage::SetRunAttribute(params) => {
                set_run_attribute(&inner, game_id, params).await
            }
            ClientMessage::TakeSnapshot(snapshot) => {
                let label = snapshot.label;
                self.runs
                    .request_snapshot(&self.inner, game_id, token, label);
                Ok(Reply::Scheduled)
            }
        }
    }

    async fn unlock(
        &self,
        engine: &LapisEngine,
        game_id: Uuid,
        token: &Token,
        report: Reported,
    ) -> Result<Reply, Refusal> {
        let unlocked_at = match &report.unlocked_at {
            None => None,
            Some(text) => {
                let time = DateTime::parse_from_rfc3339(text);
                let time = time.map_err(|_| Refusal::INVALID_PARAMS)?;
                Some(time.with_timezone(&Utc).min(Utc::now()))
            }
        };
        let name = &report.api_name;
        if name.len() <= MAX_API_NAME_BYTES && !self.runs.admit_name(game_id, token, name) {
            return Err(Refusal::new(TOO_MANY_ACHIEVEMENTS));
        }
        let report = AchievementReport {
            api_name: report.api_name,
            unlocked_at,
            current: report.current,
            max: report.max,
            source: None,
        };
        let done = engine.unlock_achievement(game_id, report).await;
        let done = done.map_err(refusal)?;
        let text = |t: DateTime<Utc>| t.to_rfc3339_opts(SecondsFormat::AutoSi, true);
        Ok(Reply::Achievement(AchievementUnlockedResult {
            first_unlock: done.first_unlock,
            unlocked_at: done.progress.unlocked_at.map(text),
            current: done.progress.current,
            max: done.progress.max,
        }))
    }
}

#[cfg(test)]
#[path = "ipc_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "ipc_cap_tests.rs"]
mod cap_tests;
