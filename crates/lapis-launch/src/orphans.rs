//! Games an earlier engine started and recovery found still running. Nothing can wait on
//! their processes, so they are polled and, once gone, cleaned up like any other run.

use std::sync::Arc;

use chrono::Utc;
use lapis_domain::PlaySession;
use lapis_saves::ResolveContext;
use uuid::Uuid;

use crate::control::Permit;
use crate::launcher::Engine;
use crate::postexit::{Ended, RunRecord, post_exit, run_record_key};
use crate::{ExitSummary, LaunchEvent, Result, liveness};

pub(crate) async fn watch(engine: Arc<Engine>, game_id: Uuid, _permit: Permit) {
    let ended = loop {
        // Shutting down leaves the game to the next engine.
        tokio::select! {
            biased;
            () = engine.closed() => return,
            () = tokio::time::sleep(engine.config.orphan_poll) => {}
        }
        // A store that can't be read now is asked again at the next poll.
        if let Ok(Some(ended)) = engine.blocking(move |e| gone(e, game_id)).await {
            break ended;
        }
    };
    let mut summary = ExitSummary::default();
    post_exit(&engine, ended, Utc::now(), &mut summary).await;
    engine.emit(LaunchEvent::Exited { game_id, summary });
}

fn alive(session: &PlaySession) -> bool {
    session
        .pid
        .is_some_and(|pid| liveness::is_alive(pid, session.process_started))
}

/// What to clean up after, once no open session of the game has a live process.
fn gone(engine: &Engine, game_id: Uuid) -> Result<Option<Ended>> {
    let mut open = engine.store.list_open_sessions()?;
    open.retain(|s| s.game_id == game_id);
    if open.iter().any(alive) {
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
        .zip(install_dir.clone())
        .map(|(record, install_dir)| {
            let context = ResolveContext {
                env: engine.config.host.clone(),
                runtime: record.runtime,
                install_dir,
                prefix: record.prefix,
                users: record.users,
            };
            (context, record.fingerprint)
        });
    Ok(Some(Ended {
        started_at: session.as_ref().map_or_else(Utc::now, |s| s.started_at),
        session_id: session.map(|s| s.id),
        game: Arc::new(game),
        install_dir,
        saves,
    }))
}

#[cfg(test)]
#[path = "orphans_tests.rs"]
mod tests;
