//! What happens once the game has exited. Every step runs, whatever the others did, except
//! that the config isn't restored under an overlay that can't be taken off.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use lapis_domain::{GameEntity, PrefixTarget, RUN_RECORD_PREFIX, Runtime, SettingKey};
use lapis_saves::{ResolveContext, SaveSession, StoreUsers};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::launcher::Engine;
use crate::post_exit_sync::instant_of;
use crate::prelaunch::resolve_saves;
use crate::script_plan::{ScriptPlan, notice, plan, run_steps};
use crate::suspend::thaw;
use crate::{ExitSummary, Hook, IpcToken, LaunchError, LaunchNotice};

/// What a later engine needs to snapshot the saves of a run it didn't start.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RunRecord {
    pub session_id: Uuid,
    pub runtime: Runtime,
    pub prefix: Option<PrefixTarget>,
    /// Of the saves before the run.
    pub fingerprint: Option<String>,
    /// The accounts the saves resolved with, so that a later engine finds the same folders
    /// even if the setting has changed since.
    #[serde(default)]
    pub users: StoreUsers,
    /// What the run proves itself with on the IPC, so a later engine knows it again.
    #[serde(default)]
    pub ipc_token: Option<IpcToken>,
}

pub(crate) fn run_record_key(game_id: Uuid) -> SettingKey<RunRecord> {
    SettingKey::scoped(&RUN_RECORD_PREFIX, game_id)
}

/// A run whose process is gone.
pub(crate) struct Ended {
    pub game: Arc<GameEntity>,
    pub session_id: Option<Uuid>,
    pub started_at: DateTime<Utc>,
    pub install_dir: Option<PathBuf>,
    /// How to find the saves and what they were; `None` when the run wasn't recorded.
    pub saves: Option<(ResolveContext, Option<String>)>,
    /// The scripts the run was started with; `None` plans them from today's settings.
    pub scripts: Option<ScriptPlan>,
}

/// Playtime, the processes still frozen, the post-exit script, the overlays, the host's config,
/// the save snapshot, then `Installed`.
pub(crate) async fn post_exit(
    engine: &Arc<Engine>,
    run: Ended,
    ended_at: DateTime<Utc>,
    summary: &mut ExitSummary,
) {
    let Ended {
        game,
        session_id,
        started_at,
        install_dir,
        saves,
        scripts,
    } = run;
    let game_id = game.id;
    // For a run with no session; a session knows how long it was suspended.
    let elapsed = (ended_at - started_at).num_seconds();
    summary.played_seconds = u64::try_from(elapsed).unwrap_or(0);
    // From here on the run's token is refused, whatever its record still says.
    engine.tokens().insert(game_id, None);

    {
        let _suspension = engine.suspension.lock().await;
        if let Some(session_id) = session_id {
            let ended = engine
                .blocking(move |e| Ok(e.store.end_session(session_id, ended_at)?))
                .await;
            match ended {
                Ok(played) => summary.played_seconds = played.unwrap_or(0),
                Err(error) => summary.errors.push(format!("playtime: {error}")),
            }
        }
        // After the session ended, so that resuming what the game left behind counts none.
        let thawed = engine
            .blocking(move |e| thaw(&e.store, e.runner.as_ref(), game_id))
            .await;
        if let Err(error) = thawed {
            summary.errors.push(format!("suspended processes: {error}"));
        }
    }

    run_post_exit(engine, &game, install_dir.as_deref(), scripts, summary).await;

    // Before the profile: an overlay may have gone over a file the profile swapped, and a
    // restore would then keep the overlay's content as the profile's.
    match engine.strip_overlays(game_id).await {
        Ok(_) => {
            if let Err(error) = engine.restore_profile(game_id).await {
                summary.errors.push(format!("config profile: {error}"));
            }
        }
        Err(error) => {
            summary.errors.push(format!("overlay: {error}"));
            let deferred = "config profile: not restored until the overlays are off";
            summary.errors.push(deferred.to_owned());
        }
    }

    match saves {
        Some((context, fingerprint)) => {
            let _saving = engine.saving.lock().await;
            let saved = engine
                .blocking(move |e| {
                    let Some(resolution) = resolve_saves(&context, &game, &e.data_dir)? else {
                        return Ok(None);
                    };
                    let session = SaveSession::new(
                        &e.store,
                        &e.snapshot_dir(),
                        game_id,
                        &e.config.device_id,
                        resolution.locations,
                    );
                    // A flush during the run moved what the saves are compared with.
                    let record: Option<RunRecord> =
                        e.store.setting(&run_record_key(game_id)).ok().flatten();
                    let before = match record {
                        Some(record) if Some(record.session_id) == session_id => record.fingerprint,
                        _ => fingerprint,
                    };
                    Ok(Some(session.post_exit(before.as_deref(), Utc::now())?))
                })
                .await;
            match saved {
                Ok(Some(save_id)) => summary.save_id = save_id,
                Ok(None) => summary.notices.push(LaunchNotice::PrefixNotInitialised),
                Err(error) => summary.errors.push(format!("saves: {error}")),
            }
        }
        None => summary
            .errors
            .push("saves: no snapshot, the run was not recorded".to_owned()),
    }

    let released = engine
        .blocking(move |e| {
            // Before the release: after it, both may belong to the next run.
            e.live().remove(&game_id);
            // Left behind, it matches no later session.
            let _ = e.store.remove_setting(&run_record_key(game_id));
            e.tokens().remove(&game_id);
            crate::run_attributes::end(e, game_id);
            Ok(e.store.release_running(game_id)?)
        })
        .await;
    if let Err(error) = released {
        summary.errors.push(format!("game state: {error}"));
    }

    // Last: the game is free again, so the sync may restore its saves, and the run's
    // connections close only when this returns.
    crate::post_exit_sync::run(engine, game_id, instant_of(ended_at)).await;
}

/// The post-exit scripts. Each failure is a notice, and an error unless it may be ignored.
async fn run_post_exit(
    engine: &Arc<Engine>,
    game: &Arc<GameEntity>,
    install_dir: Option<&Path>,
    scripts: Option<ScriptPlan>,
    summary: &mut ExitSummary,
) {
    let plan = match scripts {
        Some(plan) => plan,
        None => {
            let record = Arc::clone(game);
            match engine.blocking(move |e| plan(&e.store, &record)).await {
                Ok(plan) => plan,
                Err(error) => {
                    summary.errors.push(format!("scripts: {error}"));
                    return;
                }
            }
        }
    };
    let Some(dir) = install_dir else {
        if let Some((scope, script)) = plan.steps(Hook::PostExit).first() {
            let error = LaunchError::NotInstalled(game.id);
            if !script.continue_on_error {
                summary.errors.push(error.to_string());
            }
            summary.notices.push(notice(Hook::PostExit, *scope, &error));
        }
        return;
    };
    for failure in run_steps(engine, &plan, Hook::PostExit, game, dir, false).await {
        if !failure.continue_on_error {
            summary.errors.push(failure.error.to_string());
        }
        summary.notices.push(failure.notice(Hook::PostExit));
    }
}
