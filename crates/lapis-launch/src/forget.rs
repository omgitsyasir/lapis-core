//! Declaring over a game an earlier engine started, without touching any process: for a PID
//! that another program now has, or a game the player doesn't want waited for.

use std::sync::Arc;

use chrono::Utc;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use crate::estimate::{Closing, close_runs};
use crate::launcher::Engine;
use crate::postexit::run_record_key;
use crate::suspend::thaw;
use crate::{GameLauncher, LaunchError, LaunchEvent, Result};

/// A request to an orphan's watcher to forget its game.
type Forget = oneshot::Sender<Result<()>>;
pub(crate) type ForgetSender = mpsc::UnboundedSender<Forget>;
pub(crate) type ForgetReceiver = mpsc::UnboundedReceiver<Forget>;

impl GameLauncher {
    /// Ends the run of a game an earlier engine started, **killing nothing**: a suspended game
    /// is resumed, playtime is estimated as at recovery, the overlays are taken off and then
    /// the config profile restored, and the game is `Installed` again. The run counts as over,
    /// even if the process is still there. No hook runs and no save is recorded. A game this launcher
    /// started is refused; [`stop`](Self::stop) it instead.
    pub async fn forget_run(&self, game_id: Uuid) -> Result<()> {
        let permit = self.engine.enter()?;
        let engine = Arc::clone(&self.engine);
        tokio::spawn(async move {
            let _permit = permit;
            route(&engine, game_id).await
        })
        .await?
    }
}

async fn route(engine: &Arc<Engine>, game_id: Uuid) -> Result<()> {
    if engine.live().contains_key(&game_id) {
        return Err(LaunchError::Watched(game_id));
    }
    let watcher = engine.watchers().get(&game_id).cloned();
    let Some(watcher) = watcher else {
        return forget(engine, game_id, false).await;
    };
    // A watcher that has finished, or finishes first, has already cleaned up.
    let gone = || LaunchError::NotRunning(game_id);
    let (reply, answer) = oneshot::channel();
    watcher.send(reply).map_err(|_| gone())?;
    answer.await.map_err(|_| gone())?
}

/// Forgets the run of `game_id`. Without a watcher there must be an open session: a save
/// operation holds a game `Running` with none.
pub(crate) async fn forget(engine: &Arc<Engine>, game_id: Uuid, watched: bool) -> Result<()> {
    // Held until the game is released, so that no next run's config goes in under a flush
    // still reading this one's saves. Nothing may take it while holding `suspension`.
    let _saving = engine.saving.lock().await;
    let _suspension = engine.suspension.lock().await;
    let running = engine.blocking(move |e| close(e, game_id, watched)).await?;
    // A failed strip keeps its marker and a failed restore its journal, for the next launch
    // or recovery to retry.
    engine.undo_swaps(game_id).await;
    engine
        .blocking(move |e| {
            // Left behind, it matches no later session.
            let _ = e.store.remove_setting(&run_record_key(game_id));
            crate::run_attributes::end(e, game_id);
            if running {
                e.store.release_running(game_id)?;
            }
            Ok(())
        })
        .await?;
    engine.emit(LaunchEvent::Forgotten { game_id });
    Ok(())
}

/// Thaws the game and closes its sessions. Returns whether it was running. Nothing is
/// changed if it can't be thawed, and it is an error if a session can't be closed, so that
/// the game isn't released with time nothing would count.
fn close(engine: &Engine, game_id: Uuid, watched: bool) -> Result<bool> {
    // A launch may have claimed the game since it was looked for.
    if engine.live().contains_key(&game_id) {
        return Err(LaunchError::Watched(game_id));
    }
    let game = engine.store.game(game_id)?;
    let game = game.ok_or(LaunchError::NotRunning(game_id))?;
    let mut open = engine.store.list_open_sessions()?;
    open.retain(|s| s.game_id == game_id);
    if !watched && open.is_empty() {
        return Err(LaunchError::NotRunning(game_id));
    }
    let now = Utc::now();
    thaw(&engine.store, engine.runner.as_ref(), game_id)?;
    let host = &engine.config.host;
    let mut closing = Closing::default();
    let data_dir = &engine.data_dir;
    close_runs(
        &engine.store,
        host,
        data_dir,
        game_id,
        open,
        now,
        &mut closing,
    );
    // A save folder that can't be read leaves the sessions closed, which is no failure.
    let open = engine.store.list_open_sessions()?;
    if open.iter().any(|s| s.game_id == game_id) {
        let reasons: Vec<_> = closing.failed.into_iter().map(|f| f.reason).collect();
        let reason = reasons.join("; ");
        return Err(LaunchError::ForgetFailed { game_id, reason });
    }
    Ok(game.state.is_running())
}

#[cfg(test)]
#[path = "forget_tests.rs"]
mod tests;
