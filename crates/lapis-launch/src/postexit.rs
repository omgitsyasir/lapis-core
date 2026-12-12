//! What happens once the game has exited. Every step runs, whatever the others did.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use lapis_saves::SaveSession;

use crate::launcher::{Engine, Run};
use crate::prelaunch::resolve_saves;
use crate::scripts::run_hook;
use crate::{ExitSummary, Hook, LaunchNotice};

/// Playtime, the post-exit script, the host's config, the save snapshot, then `Installed`.
pub(crate) async fn post_exit(
    engine: &Arc<Engine>,
    run: Run,
    ended_at: DateTime<Utc>,
    summary: &mut ExitSummary,
) {
    let Run {
        game,
        context,
        fingerprint,
        session_id,
        started_at,
        ..
    } = run;
    let game_id = game.id;
    let played = (ended_at - started_at).num_seconds();
    summary.played_seconds = u64::try_from(played).unwrap_or(0);

    if let Some(session_id) = session_id {
        let ended = engine
            .blocking(move |e| Ok(e.store.end_session(session_id, ended_at)?))
            .await;
        if let Err(error) = ended {
            summary.errors.push(format!("playtime: {error}"));
        }
    }

    if let Some(script) = &game.scripts.post_exit {
        let ran = run_hook(
            engine.runner.as_ref(),
            Hook::PostExit,
            script,
            &context.install_dir,
            engine.config.hook_timeout,
        )
        .await;
        if let Err(error) = ran {
            if !script.continue_on_error {
                summary.errors.push(error.to_string());
            }
            summary.notices.push(LaunchNotice::ScriptFailed {
                hook: Hook::PostExit,
                reason: error.to_string(),
            });
        }
    }

    if let Err(error) = engine.restore_profile(game_id).await {
        summary.errors.push(format!("config profile: {error}"));
    }

    let saved = engine
        .blocking(move |e| {
            let Some(resolution) = resolve_saves(&context, &game)? else {
                return Ok(None);
            };
            let session = SaveSession::new(
                &e.store,
                &e.snapshot_dir(),
                game_id,
                &e.config.device_id,
                resolution.locations,
            );
            Ok(Some(session.post_exit(fingerprint.as_deref(), Utc::now())?))
        })
        .await;
    match saved {
        Ok(Some(save_id)) => summary.save_id = save_id,
        Ok(None) => summary.notices.push(LaunchNotice::PrefixNotInitialised),
        Err(error) => summary.errors.push(format!("saves: {error}")),
    }

    let released = engine
        .blocking(move |e| Ok(e.store.release_running(game_id)?))
        .await;
    if let Err(error) = released {
        summary.errors.push(format!("game state: {error}"));
    }
}
