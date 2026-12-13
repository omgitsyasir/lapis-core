//! Games an earlier engine started and recovery found still running. Nothing can wait on
//! their processes, so they are polled and, once gone, cleaned up like any other run.

use std::pin::pin;
use std::sync::Arc;

use chrono::Utc;
use tokio::time::Instant;
use uuid::Uuid;

use crate::control::Permit;
use crate::estimate::run_context;
use crate::forget::{ForgetReceiver, forget};
use crate::launcher::Engine;
use crate::postexit::{Ended, RunRecord, post_exit, run_record_key};
use crate::supervise::heartbeat;
use crate::{ExitSummary, LaunchEvent, Result, liveness};

pub(crate) async fn watch(
    engine: Arc<Engine>,
    game_id: Uuid,
    mut forgetting: ForgetReceiver,
    _permit: Permit,
) {
    let mut beats = heartbeat(&engine);
    let mut poll = pin!(tokio::time::sleep(engine.config.orphan_poll));
    let ended = loop {
        tokio::select! {
            biased;
            // Shutting down leaves the game to the next engine.
            () = engine.closed() => return beat(&engine, game_id).await,
            // Asked for here, so that an exit is cleaned up after or forgotten, never both.
            Some(reply) = forgetting.recv() => {
                let forgotten = forget(&engine, game_id, true).await;
                let done = forgotten.is_ok();
                // The asker may be gone; what was done stays done.
                let _ = reply.send(forgotten);
                if done {
                    return;
                }
            }
            _ = beats.tick() => beat(&engine, game_id).await,
            () = &mut poll => {
                // A store that can't be read now is asked again at the next poll.
                if let Ok(Some(ended)) = engine.blocking(move |e| gone(e, game_id)).await {
                    break ended;
                }
                poll.as_mut().reset(Instant::now() + engine.config.orphan_poll);
            }
        }
    };
    // Whoever asks from here on is told the game is not running.
    drop(forgetting);
    let mut summary = ExitSummary::default();
    post_exit(&engine, ended, Utc::now(), &mut summary).await;
    engine.emit(LaunchEvent::Exited { game_id, summary });
}

/// Notes as seen the sessions whose own process is running. One with no start mark can't be
/// told from a reused PID, so it is never noted and can't gain time.
async fn beat(engine: &Arc<Engine>, game_id: Uuid) {
    // A beat that fails only makes a later estimate coarser.
    let _ = engine
        .blocking(move |e| {
            let open = e.store.list_open_sessions()?;
            for session in open.iter().filter(|s| s.game_id == game_id) {
                let verified = session.process_started.is_some()
                    && session
                        .pid
                        .is_some_and(|pid| liveness::is_alive(pid, session.process_started));
                if verified {
                    e.store.touch_session(session.id, Utc::now())?;
                }
            }
            Ok(())
        })
        .await;
}

/// What to clean up after, once no open session of the game has a live process.
fn gone(engine: &Engine, game_id: Uuid) -> Result<Option<Ended>> {
    let mut open = engine.store.list_open_sessions()?;
    open.retain(|s| s.game_id == game_id);
    if open.iter().any(liveness::session_alive) {
        return Ok(None);
    }
    let Some(game) = engine.store.game(game_id)? else {
        return Ok(None);
    };
    let record: Option<RunRecord> = engine
        .store
        .setting(&run_record_key(game_id))
        .ok()
        .flatten();
    let recorded = record
        .as_ref()
        .and_then(|r| open.iter().position(|s| s.id == r.session_id));
    // The recorded session is the run; failing that, the newest.
    let session = recorded.or_else(|| open.len().checked_sub(1));
    let session = session.map(|index| open.remove(index));
    for stale in open {
        engine.store.abandon_session(stale.id)?;
    }

    let install_dir = game.install_dir.clone();
    let saves = record
        .filter(|_| recorded.is_some())
        .and_then(|record| run_context(&engine.config.host, &game, record));
    Ok(Some(Ended {
        started_at: session.as_ref().map_or_else(Utc::now, |s| s.started_at),
        session_id: session.map(|s| s.id),
        game: Arc::new(game),
        install_dir,
        saves,
        scripts: None,
    }))
}

#[cfg(test)]
#[path = "orphans_tests.rs"]
mod tests;
