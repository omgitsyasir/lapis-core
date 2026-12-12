//! Watching a started game until it exits, or until the launcher lets go of it.

use std::path::PathBuf;
use std::pin::pin;
use std::sync::Arc;

use chrono::Utc;

use crate::launcher::{Engine, Run};
use crate::postexit::{Ended, post_exit};
use crate::scripts::run_hook;
use crate::{ExitSummary, Hook, LaunchEvent, LaunchNotice};

pub(crate) async fn supervise(engine: &Arc<Engine>, mut run: Run) -> ExitSummary {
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
        // Exit is looked at first: a game seen to exit gets its clean-up even while
        // shutting down. The hook is waited for either way, so its time limit holds.
        while !(hooked && (exited.is_some() || detaching)) {
            tokio::select! {
                biased;
                result = &mut exit, if exited.is_none() => exited = Some(result),
                error = &mut hook, if !hooked => (hooked, hook_error) = (true, error),
                () = &mut closed, if !detaching => detaching = true,
            }
        }
        (exited, hook_error)
    };

    if let Some(error) = hook_error {
        summary.notices.push(LaunchNotice::ScriptFailed {
            hook: Hook::PostLaunch,
            reason: error.to_string(),
        });
    }
    let Some((exit, ended_at)) = exited else {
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
