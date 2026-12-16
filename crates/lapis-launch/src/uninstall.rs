//! Uninstalling. [`GameLauncher::uninstall_plan`] says what would go and changes nothing;
//! [`GameLauncher::uninstall`] claims the game, plans again, journals the plan and only then
//! deletes, so that a stop in between is either undone or finished on the next start.

use std::sync::Arc;

use chrono::Utc;
use lapis_domain::GameEntity;
use lapis_domain::{UninstallItem, UninstallOptions, UninstallPlan, UninstallReport};
use lapis_saves::{
    ResolveContext, SaveLocation, SaveSession, SavesError, list_files, resolve_snapshot_locations,
};
use lapis_store::StoreError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::emulator_saves::emulator_save_dir;
use crate::launcher::Engine;
use crate::uninstall_guard::Disk;
use crate::uninstall_plan::{Built, build};
use crate::uninstall_run::carry_out;
use crate::{GameLauncher, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Phase {
    /// Nothing has been deleted.
    Preparing,
    Deleting,
}

/// What a later engine needs to undo or finish an uninstall.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Journal {
    pub phase: Phase,
    pub options: UninstallOptions,
    #[serde(default)]
    pub items: Vec<Doomed>,
}

/// An item to delete.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Doomed {
    pub item: UninstallItem,
    /// Of a save file: it goes only while it still holds this.
    #[serde(default)]
    pub blake3: Option<String>,
}

impl GameLauncher {
    /// What [`uninstall`](Self::uninstall) would do now. Changes nothing.
    pub async fn uninstall_plan(
        &self,
        game_id: Uuid,
        options: UninstallOptions,
    ) -> Result<UninstallPlan> {
        let _permit = self.engine.enter()?;
        self.engine
            .blocking(move |e| {
                let game = e.store.uninstall_ready(game_id)?;
                Ok(build(&disk(e), &game, &options)?.plan)
            })
            .await
    }

    /// Removes what `options` asks for. Saves that are about to go are recorded in the save
    /// history first. Dropping the returned future leaves the work to finish.
    pub async fn uninstall(
        &self,
        game_id: Uuid,
        options: UninstallOptions,
    ) -> Result<UninstallReport> {
        let permit = self.engine.enter()?;
        let engine = Arc::clone(&self.engine);
        tokio::spawn(async move {
            let _permit = permit;
            run(&engine, game_id, options).await
        })
        .await?
    }
}

async fn run(
    engine: &Arc<Engine>,
    game_id: Uuid,
    options: UninstallOptions,
) -> Result<UninstallReport> {
    let journal = Journal {
        phase: Phase::Preparing,
        options: options.clone(),
        items: Vec::new(),
    };
    engine
        .blocking(move |e| {
            e.store.claim_uninstall(game_id, &journal)?;
            Ok(())
        })
        .await?;
    let (built, safety_save_id) = match prepare(engine, game_id, options.clone()).await {
        Ok(prepared) => prepared,
        Err(error) => {
            // Nothing is deleted yet. A release that fails is made again on the next start.
            let _ = engine
                .blocking(move |e| Ok(e.store.release_uninstall(game_id)?))
                .await;
            return Err(error);
        }
    };
    engine
        .blocking(move |e| {
            let done = carry_out(&disk(e), game_id, &options, &built.items)?;
            let mut kept = built.plan.kept;
            kept.extend(done.changed);
            Ok(UninstallReport {
                game_id,
                removed: done.removed,
                kept,
                safety_save_id,
                record_removed: options.remove_record,
            })
        })
        .await
}

/// Undoes the swaps, plans, records the saves that are at risk and journals the plan.
async fn prepare(
    engine: &Arc<Engine>,
    game_id: Uuid,
    options: UninstallOptions,
) -> Result<(Built, Option<String>)> {
    if options.files || options.saves || options.remove_record {
        // An overlay or a swap that can't be undone doesn't stop an uninstall. The config
        // stays swapped under an overlay that is to stay.
        let stripped = engine.strip_overlays(game_id).await.is_ok();
        if stripped || options.files {
            let _ = engine.restore_profile(game_id).await;
        }
    }
    engine
        .blocking(move |e| {
            let game = e.store.game(game_id)?;
            let game = game.ok_or_else(|| StoreError::NotFound {
                entity: "game",
                id: game_id.to_string(),
            })?;
            let mut built = build(&disk(e), &game, &options)?;
            let mut safety = None;
            if built.plan.safety_snapshot {
                let session = SaveSession::new(
                    &e.store,
                    &e.snapshot_dir(),
                    game_id,
                    &e.config.device_id,
                    built.locations,
                );
                safety = session.pre_launch(Utc::now())?.fingerprint;
                built = build(&disk(e), &game, &options)?;
            }
            let journal = Journal {
                phase: Phase::Deleting,
                options,
                items: built.items.clone(),
            };
            e.store.save_uninstall(game_id, &journal)?;
            Ok((built, safety))
        })
        .await
}

fn disk(engine: &Engine) -> Disk<'_> {
    Disk {
        store: &engine.store,
        host: &engine.config.host,
        data_dir: &engine.data_dir,
    }
}

/// What a safety snapshot would cover.
pub(crate) struct Safety {
    pub locations: Vec<SaveLocation>,
    /// Whether any of them holds a file: saves, snapshotted config or emulator saves.
    pub held: bool,
}

/// The locations of the safety snapshot when the uninstall removes something and keeps the
/// save history. Without a context to resolve them in (a Wine or Proton game with no prefix
/// given) there are none.
pub(crate) fn safety_locations(
    disk: &Disk<'_>,
    context: Option<ResolveContext>,
    game: &GameEntity,
    options: &UninstallOptions,
) -> Result<Safety> {
    let removes = options.files || options.saves || options.remove_record;
    let mut safety = Safety {
        locations: Vec::new(),
        held: false,
    };
    let Some(context) = context.filter(|_| removes && !options.snapshots) else {
        return Ok(safety);
    };
    safety.locations = snapshot_locations(disk, &context, game)?;
    for location in &safety.locations {
        if !list_files(location)?.0.is_empty() {
            safety.held = true;
            break;
        }
    }
    Ok(safety)
}

/// Every location a launch snapshot covers, with a full path. None while the prefix is missing.
fn snapshot_locations(
    disk: &Disk<'_>,
    context: &ResolveContext,
    game: &GameEntity,
) -> Result<Vec<SaveLocation>> {
    let emulator = emulator_save_dir(disk.data_dir, game.id);
    match resolve_snapshot_locations(context, game, &emulator) {
        Ok(resolution) => Ok(resolution
            .locations
            .into_iter()
            .filter(|l| l.path.is_absolute())
            .collect()),
        Err(SavesError::PrefixNotFound(_)) => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
#[path = "uninstall_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "uninstall_snapshot_tests.rs"]
mod snapshot_tests;
