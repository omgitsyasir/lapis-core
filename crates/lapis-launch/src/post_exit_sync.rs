//! The work the clean-up after a run waits for, without owning it: the engine's sync of the
//! game's saves (`protocol/v1/lapis-sync.md` §5.5).

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

use crate::launcher::Engine;

pub type PostExitFuture = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// Called once the game's saves have been recorded and it is released. The clean-up waits for
/// the future up to [`LauncherConfig::post_exit_sync_cap`](crate::LauncherConfig) after the
/// exit; past that the future carries on detached.
pub trait PostExitSync: Send + Sync + fmt::Debug {
    fn after_exit(&self, game_id: Uuid) -> PostExitFuture;
}

/// Runs the hook, if any, as a task of its own and waits for it until the cap. The task is
/// never cancelled: the run's clean-up ends, the sync does not.
pub(crate) async fn run(engine: &Arc<Engine>, game_id: Uuid, exited: Instant) {
    let Some(hook) = engine.config.post_exit_sync.as_ref() else {
        return;
    };
    let work = tokio::spawn(hook.after_exit(game_id));
    let deadline = exited + engine.config.post_exit_sync_cap;
    // A sync that failed or panicked has nothing to tell the clean-up.
    let _ = timeout_at(deadline, work).await;
}

/// When the game exited, on the clock timers use.
pub(crate) fn instant_of(ended_at: DateTime<Utc>) -> Instant {
    let ago = (Utc::now() - ended_at).to_std().unwrap_or_default();
    Instant::now().checked_sub(ago).unwrap_or_else(Instant::now)
}

#[cfg(test)]
#[path = "post_exit_sync_tests.rs"]
mod tests;
