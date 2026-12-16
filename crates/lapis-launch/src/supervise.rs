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
use crate::script_plan::run_steps;
use crate::{ExitSummary, Hook, LaunchEvent};

pub(crate) async fn supervise(
    engine: &Arc<Engine>,
    mut run: Run,
    companion: &mut Option<Companion>,
) -> ExitSummary {
    let mut summary = ExitSummary::default();
    let game = Arc::clone(&run.game);
    let install_dir: PathBuf = run.context.install_dir.clone();

    let (exited, hook_notices) = {
        let exit = async {
            let exit = run.process.wait().await;
            (exit, Utc::now())
        };
        let hook = async {
            let plan = &run.scripts;
            let failures =
                run_steps(engine, plan, Hook::PostLaunch, &game, &install_dir, false).await;
            let notices = failures.iter().map(|f| f.notice(Hook::PostLaunch));
            notices.collect::<Vec<_>>()
        };
        let (mut exit, mut hook, mut closed) = (pin!(exit), pin!(hook), pin!(engine.closed()));
        let (mut exited, mut hook_notices) = (None, Vec::new());
        let (mut hooked, mut detaching) = (false, false);
        let mut heartbeat = heartbeat(engine);
        // Exit is looked at first: a game seen to exit gets its clean-up even while
        // shutting down. The hook is waited for either way, so its time limit holds.
        while !(hooked && (exited.is_some() || detaching)) {
            tokio::select! {
                biased;
                result = &mut exit, if exited.is_none() => {
                    exited = Some(result);
                    exit_of(engine, companion);
                }
                found = &mut hook, if !hooked => (hooked, hook_notices) = (true, found),
                () = &mut closed, if !detaching => detaching = true,
                _ = heartbeat.tick(), if exited.is_none() => beat(engine, run.session_id).await,
            }
        }
        (exited, hook_notices)
    };

    // A detach gets here without an exit.
    if exited.is_none()
        && let Some(companion) = companion.as_mut()
    {
        companion.stop();
    }

    summary.notices.extend(hook_notices);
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
        scripts: Some(run.scripts),
    };
    post_exit(engine, ended, ended_at, &mut summary).await;
    // The run's connections close with `Exited`, so its companion has until then.
    if let Some(companion) = companion.as_mut() {
        companion.stop();
    }
    engine.emit(LaunchEvent::Exited {
        game_id,
        summary: summary.clone(),
    });
    summary
}

/// The game is gone. A companion is stopped now unless a post-exit sync makes the clean-up
/// long, when it is given until the clean-up ends (and never past the cap).
fn exit_of(engine: &Engine, companion: &mut Option<Companion>) {
    if let Some(companion) = companion.as_mut() {
        companion.exited();
        if engine.config.post_exit_sync.is_none() {
            companion.stop();
        }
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
