//! Snapshotting and restoring saves outside a launch, under the same claim as one, so a
//! game is never launched while its saves are being read or written.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use lapis_domain::{GameEntity, PrefixTarget, Runtime};
use lapis_saves::{
    NodeTarget, PreLaunch, ResolveContext, RestoreReport, SaveSession, resolve_snapshot_locations,
};

use crate::emulator_saves::emulator_save_dir;
use crate::identity::store_users;
use crate::launcher::{Engine, claim_error};
use crate::select::{Choice, choose_for_saves};
use crate::{GameLauncher, LaunchError, LaunchRequest, Result};

/// What following another device's save node came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastForward {
    /// The node's files are in place and this device's head is the node.
    Restored,
    /// The live saves differ from this device's head: they were recorded as a new state of
    /// this device (`save_id`, when there was anything to record) and nothing was restored.
    Diverged { save_id: Option<String> },
    /// The game isn't installed here.
    NotHere,
}

impl GameLauncher {
    /// Records the saves as they are now. `request` says which game and how it would be
    /// run, which decides where its saves are. Nothing has to be able to run.
    pub async fn snapshot_saves(&self, request: LaunchRequest) -> Result<PreLaunch> {
        self.with_saves(request, |session| Ok(session.pre_launch(Utc::now())?))
            .await
    }

    /// Puts an earlier save state back, keeping the one it replaces.
    pub async fn restore_saves(
        &self,
        request: LaunchRequest,
        save_id: &str,
    ) -> Result<RestoreReport> {
        let save_id = save_id.to_owned();
        self.with_saves(request, move |session| {
            Ok(session.restore(&save_id, Utc::now())?)
        })
        .await
    }

    /// Makes this device follow another device's save node `node` (whose manifest blob is
    /// `manifest`; its file blobs must be local). Where the live saves still equal this
    /// device's head the node is restored and becomes the head; otherwise the live saves are
    /// recorded first as this device's own new state, so that nothing is lost, and the
    /// histories now diverge. A game that isn't installed here has nothing to follow.
    pub async fn fast_forward(
        &self,
        request: LaunchRequest,
        node: String,
        manifest: String,
    ) -> Result<FastForward> {
        let done = self
            .with_saves(request, move |session| {
                if !session.live_matches_head()? {
                    let kept = session.pre_launch(Utc::now())?;
                    return Ok(FastForward::Diverged {
                        save_id: kept.fingerprint,
                    });
                }
                let save_id = session.import_manifest(&manifest)?;
                let target = NodeTarget::Adopt { node, manifest };
                session.restore_node(&save_id, target, Utc::now())?;
                Ok(FastForward::Restored)
            })
            .await;
        match done {
            Err(LaunchError::NotInstalled(_)) => Ok(FastForward::NotHere),
            other => other,
        }
    }

    /// [`restore_saves`](Self::restore_saves) of the imported snapshot `save_id`, recorded
    /// as `target` in the shared save history.
    pub async fn restore_node(
        &self,
        request: LaunchRequest,
        save_id: String,
        target: NodeTarget,
    ) -> Result<RestoreReport> {
        self.with_saves(request, move |session| {
            Ok(session.restore_node(&save_id, target, Utc::now())?)
        })
        .await
    }

    /// Records the saves as they are as the merge node `target` names, writing no files.
    pub async fn record_merge(
        &self,
        request: LaunchRequest,
        target: NodeTarget,
        saved_at: DateTime<Utc>,
    ) -> Result<()> {
        self.with_saves(request, move |session| {
            Ok(session.record_merge(target, saved_at, Utc::now())?)
        })
        .await
    }

    /// Dropping the returned future leaves the work to finish and release the game.
    async fn with_saves<T: Send + 'static>(
        &self,
        request: LaunchRequest,
        work: impl FnOnce(&SaveSession<'_>) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let permit = self.engine.enter()?;
        let engine = Arc::clone(&self.engine);
        tokio::spawn(async move {
            let _permit = permit;
            claimed(&engine, request, work).await
        })
        .await?
    }
}

async fn claimed<T: Send + 'static>(
    engine: &Arc<Engine>,
    request: LaunchRequest,
    work: impl FnOnce(&SaveSession<'_>) -> Result<T> + Send + 'static,
) -> Result<T> {
    let game_id = request.game_id;
    let game = engine
        .blocking(move |e| {
            e.store
                .claim_running(game_id)
                .map_err(|error| claim_error(game_id, error))
        })
        .await?;
    let done = on_saves(engine, game, request, work).await;
    let released = engine
        .blocking(move |e| Ok(e.store.release_running(game_id)?))
        .await;
    let value = done?;
    released?;
    Ok(value)
}

async fn on_saves<T: Send + 'static>(
    engine: &Arc<Engine>,
    game: GameEntity,
    request: LaunchRequest,
    work: impl FnOnce(&SaveSession<'_>) -> Result<T> + Send + 'static,
) -> Result<T> {
    // An overlay or a swap left over from a crash must not reach the snapshot. The swap can't
    // be undone under an overlay, so a strip that fails stops here.
    engine.strip_overlays(game.id).await?;
    engine.restore_profile(game.id).await?;
    engine
        .blocking(move |e| {
            let install_dir = game
                .install_dir
                .clone()
                .filter(|_| game.is_installed_here())
                .ok_or(LaunchError::NotInstalled(game.id))?;
            let (runtime, prefix) = runs_as(e, &game, &request)?;
            let context = ResolveContext {
                env: e.config.host.clone(),
                runtime,
                install_dir,
                prefix,
                users: store_users(&e.store, &game)?,
            };
            let emulator = emulator_save_dir(&e.data_dir, game.id);
            let resolution = resolve_snapshot_locations(&context, &game, &emulator)?;
            let session = SaveSession::new(
                &e.store,
                &e.snapshot_dir(),
                game.id,
                &e.config.device_id,
                resolution.locations,
            );
            work(&session)
        })
        .await
}

/// The runtime and prefix the request's saves are in. Neither the executable nor an emulator
/// is needed for that.
fn runs_as(
    engine: &Engine,
    game: &GameEntity,
    request: &LaunchRequest,
) -> Result<(Runtime, Option<PrefixTarget>)> {
    let host = &engine.config.host;
    let runtime = match choose_for_saves(game, request, host.os, host.arch)? {
        Choice::Action(action) => action.runtime,
        Choice::Rom(_) => Runtime::Native,
    };
    let prefix = match runtime {
        Runtime::Native => None,
        Runtime::Wine | Runtime::Proton => {
            let compat = request.compat.as_ref().ok_or(LaunchError::RunnerRequired)?;
            Some(compat.prefix.clone())
        }
    };
    Ok((runtime, prefix))
}

#[cfg(test)]
#[path = "save_ops_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "save_categories_tests.rs"]
mod category_tests;
