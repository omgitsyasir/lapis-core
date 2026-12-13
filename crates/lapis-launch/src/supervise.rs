//! Watching a started game until it exits, or until the launcher lets go of it.

use std::path::PathBuf;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tokio::time::{Interval, MissedTickBehavior};
use uuid::Uuid;

use crate::companion::Companion;
use crate::launcher::{Engine, Run};
use crate::postexit::{Ended, post_exit};
use crate::scripts::run_hook;
use crate::{ExitSummary, Hook, LaunchEvent, LaunchNotice};

pub(crate) async fn supervise(
    engine: &Arc<Engine>,
    mut run: Run,
    companion: &mut Option<Companion>,
) -> ExitSummary {
    let mut summary = ExitSummary::default();
    let game = Arc::clone(&run.game);
    let install_dir: PathBuf = run.context.install_dir.clone();

    let (exited, hook_error) = {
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
        let (mut exit, mut hook, mut closed) = (pin!(exit), pin!(hook), pin!(engine.closed()));
        let (mut exited, mut hook_error) = (None, None);
        let (mut hooked, mut detaching) = (false, false);
        let mut heartbeat = heartbeat(engine);
        // Exit is looked at first: a game seen to exit gets its clean-up even while
        // shutting down. The hook is waited for either way, so its time limit holds.
        while !(hooked && (exited.is_some() || detaching)) {
            tokio::select! {
                biased;
                result = &mut exit, if exited.is_none() => {
                    exited = Some(result);
                    stop(companion);
                }
                error = &mut hook, if !hooked => (hooked, hook_error) = (true, error),
                () = &mut closed, if !detaching => detaching = true,
                _ = heartbeat.tick(), if exited.is_none() => beat(engine, run.session_id).await,
            }
        }
        (exited, hook_error)
    };

    // A detach gets here without an exit.
    stop(companion);

    if let Some(error) = hook_error {
        summary.notices.push(LaunchNotice::ScriptFailed {
            hook: Hook::PostLaunch,
            reason: error.to_string(),
        });
    }
    let Some((exit, ended_at)) = exited else {
        beat(engine, run.session_id).await;
        summary.detached = true;
        return summary;
    };
    match exit {
        Ok(code) => summary.exit_code = code,
        Err(error) => summary
            .errors
            .push(format!("waiting for the game: {error}")),
    }
    let game_id = game.id;
    let ended = Ended {
        game,
        session_id: run.session_id,
        started_at: run.started_at,
        install_dir: Some(install_dir),
        saves: Some((run.context, run.fingerprint)),
    };
    post_exit(engine, ended, ended_at, &mut summary).await;
    engine.emit(LaunchEvent::Exited {
        game_id,
        summary: summary.clone(),
    });
    summary
}

fn stop(companion: &mut Option<Companion>) {
    if let Some(companion) = companion {
        companion.stop();
    }
}

/// Ticks when a running game is due to be noted as seen, the first time at once.
pub(crate) fn heartbeat(engine: &Engine) -> Interval {
    let period = engine.config.heartbeat.max(Duration::from_millis(1));
    let mut ticks = tokio::time::interval(period);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    ticks
}

/// Notes that the session's game is running now.
async fn beat(engine: &Arc<Engine>, session_id: Option<Uuid>) {
    let Some(id) = session_id else {
        return;
    };
    // A beat that fails only makes a later estimate coarser.
    let _ = engine
        .blocking(move |e| Ok(e.store.touch_session(id, Utc::now())?))
        .await;
}
