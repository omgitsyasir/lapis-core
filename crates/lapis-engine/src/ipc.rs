//! What running games ask of the engine over the local IPC, each bound to its own run.

use std::sync::{Arc, Weak};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use lapis_domain::{StoreIdentity, is_store_id};
use lapis_launch::game_identity_key;
use lapis_rpc::{
    AchievementReport as Reported, Bound, ClientMessage, HandlerFuture, IpcServer, Refusal, Reply,
    RunHandler, Token, UserIdentity,
};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::engine::Inner;
use crate::ipc_flush::Runs;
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
        let handler = Handler {
            inner: Arc::downgrade(inner),
            runs: Arc::clone(&runs),
        };
        let server = Arc::new(bound.serve(Arc::new(handler)));
        let pump = ipc_pump::pump(
            events,
            Arc::downgrade(inner),
            Arc::clone(&server),
            Arc::clone(&runs),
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
}

impl RunHandler for Handler {
    fn hello<'a>(&'a self, token: &'a Token) -> HandlerFuture<'a, Option<Uuid>> {
        Box::pin(async move {
            let inner = self.inner.upgrade()?;
            inner.launcher.ipc_run(token.expose()).await.ok().flatten()
        })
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
        let engine = LapisEngine::of(inner);
        match message {
            // The connection refuses a second one itself.
            ClientMessage::Hello { .. } => Err(Refusal::INVALID_PARAMS),
            ClientMessage::UserIdentity(identity) => {
                identify(&engine, game_id, identity).await?;
                Ok(Reply::Empty)
            }
            ClientMessage::AchievementUnlocked(report) => {
                self.unlock(&engine, game_id, token, report).await
            }
            ClientMessage::RichPresence(presence) => {
                self.runs.presence(&self.inner, game_id, token, presence);
                Ok(Reply::Empty)
            }
            ClientMessage::SaveFlush { .. } => {
                self.runs.request_flush(&self.inner, game_id, token);
                Ok(Reply::Scheduled)
            }
            ClientMessage::SuspendRequest { .. } => {
                engine.suspend_game(game_id).await.map_err(refusal)?;
                Ok(Reply::Empty)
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
            return Err(Refusal::new("ipc.tooManyAchievements"));
        }
        let report = AchievementReport {
            api_name: report.api_name,
            unlocked_at,
            current: report.current,
            max: report.max,
        };
        let done = engine.unlock_achievement(game_id, report).await;
        let done = done.map_err(refusal)?;
        let text = |t: DateTime<Utc>| t.to_rfc3339_opts(SecondsFormat::AutoSi, true);
        Ok(Reply::Achievement {
            first_unlock: done.first_unlock,
            unlocked_at: done.progress.unlocked_at.map(text),
            current: done.progress.current,
            max: done.progress.max,
        })
    }
}

/// Keeps what the game says the player is called on a store, for this game alone. The host's
/// own setting is never written.
async fn identify(
    engine: &LapisEngine,
    game_id: Uuid,
    identity: UserIdentity,
) -> Result<(), Refusal> {
    let account = identity.account_id.as_deref();
    if !is_store_id(&identity.user_id) || !account.is_none_or(is_store_id) {
        return Err(Refusal::INVALID_PARAMS);
    }
    let kept = engine.blocking(move |inner| {
        let Some(game) = inner.store.game(game_id)? else {
            return Ok(false);
        };
        let platform = identity.platform;
        let stores = game.save_paths.iter().filter_map(|r| r.store.as_deref());
        let mut known = std::iter::once(game.canonical_id.namespace()).chain(stores);
        if !known.any(|name| name.eq_ignore_ascii_case(&platform)) {
            return Ok(false);
        }
        let key = game_identity_key(&platform, game_id);
        let identity = StoreIdentity {
            platform,
            user_id: identity.user_id,
            account_id: identity.account_id,
            display_name: identity.display_name,
        };
        inner.store.set_setting(&key, &identity)?;
        Ok(true)
    });
    match kept.await.map_err(refusal)? {
        true => Ok(()),
        false => Err(Refusal::new("ipc.platformUnknown")),
    }
}

#[cfg(test)]
#[path = "ipc_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "ipc_cap_tests.rs"]
mod cap_tests;
