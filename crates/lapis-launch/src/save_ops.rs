//! Snapshotting and restoring saves outside a launch, under the same claim as one, so a
//! game is never launched while its saves are being read or written.

use std::sync::Arc;

use chrono::Utc;
use lapis_domain::GameEntity;
use lapis_saves::{PreLaunch, ResolveContext, RestoreReport, SaveSession, resolve_rules};

use crate::launcher::{Engine, claim_error};
use crate::prelaunch::build;
use crate::{GameLauncher, LaunchError, LaunchRequest, Result};

impl GameLauncher {
    /// Records the saves as they are now. `request` says which game and how it would be
    /// run, which decides where its saves are.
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
    // A swap left over from a crash must not reach the snapshot.
    engine.restore_profile(game.id).await?;
    engine
        .blocking(move |e| {
            let install_dir = game
                .install_dir
                .clone()
                .filter(|_| game.is_installed_here())
                .ok_or(LaunchError::NotInstalled(game.id))?;
            let command = build(e, &game, &request, &install_dir)?;
            let context = ResolveContext {
                env: e.config.host.clone(),
                runtime: command.runtime,
                install_dir,
                prefix: command.prefix,
            };
            let resolution = resolve_rules(&context, &game.save_paths)?;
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

#[cfg(test)]
#[path = "save_ops_tests.rs"]
mod tests;
