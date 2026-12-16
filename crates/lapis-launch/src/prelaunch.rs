//! Everything between claiming a game and starting it. A failure leaves the undoing to the
//! caller.

use std::path::Path;
use std::sync::Arc;

use chrono::Utc;
use lapis_domain::{GameEntity, select_profile};
use lapis_saves::{
    LaunchChange, Resolution, ResolveContext, SaveSession, SavesError, apply_profile,
    resolve_snapshot_locations,
};

use crate::command::{Command, action_command, rom_command};
use crate::emulator_saves;
use crate::identity::store_users;
use crate::launcher::Engine;
use crate::overlays;
use crate::processor;
use crate::script_plan::{ScriptPlan, plan, run_pre_launch};
use crate::select::{Choice, choose};
use crate::{
    EmulatorTemplate, LaunchError, LaunchNotice, LaunchRequest, Result, emulator_setting_key,
};

pub(crate) struct Prepared {
    pub command: Command,
    /// What the game's saves resolve against, here and after it exits.
    pub context: ResolveContext,
    /// Of the saves before the run.
    pub fingerprint: Option<String>,
    /// The scripts of the run, fixed now.
    pub scripts: ScriptPlan,
}

pub(crate) async fn pre_launch(
    engine: &Arc<Engine>,
    game: &Arc<GameEntity>,
    request: LaunchRequest,
    notices: &mut Vec<LaunchNotice>,
) -> Result<Prepared> {
    let game_id = game.id;
    let install_dir = game
        .install_dir
        .clone()
        .filter(|_| game.is_installed_here())
        .ok_or(LaunchError::NotInstalled(game_id))?;

    let client_id = request.client_id.clone();
    let (record, folder) = (Arc::clone(game), install_dir.clone());
    let mut command = engine
        .blocking(move |e| build(e, &record, &request, &folder))
        .await?;

    let (record, folder) = (Arc::clone(game), install_dir.clone());
    let removed = engine
        .blocking(move |_| {
            let protection = &record.metadata.protection;
            Ok(lapis_fs::enforce_overlay_guard(&folder, protection)?)
        })
        .await?;
    if removed {
        notices.push(LaunchNotice::OverlayRemoved);
        engine
            .blocking(move |e| Ok(e.store.clear_overlay(game_id)?))
            .await?;
    }
    // Before the profile is restored: overlays went on after it.
    let (record, folder) = (Arc::clone(game), install_dir.clone());
    let (bindings, command, scripts) = engine
        .blocking(move |e| {
            let keep_marker = record.processor.enabled;
            let bindings = overlays::prepare(&e.store, game_id, &folder, keep_marker)?;
            let emulated = bindings.iter().any(|b| e.overlays.is_emulator(b));
            emulator_saves::apply(&e.store, &e.data_dir, game_id, emulated, &mut command)?;
            Ok((bindings, command, plan(&e.store, &record)?))
        })
        .await?;
    if scripts.skipped {
        notices.push(LaunchNotice::ScriptsSkipped);
    }
    // The folder is stripped, so the executable on disk is the original: the hash a
    // changed executable is told apart by.
    let processed = processor::before_launch(engine, game, notices).await;
    if let Some(executable) = command.executable.clone() {
        let folder = install_dir.clone();
        engine
            .blocking(move |_| {
                restore_exec_bit(&folder, &executable);
                Ok(())
            })
            .await?;
    }

    // A swap left over from a crash must not reach the snapshot.
    engine.restore_profile(game_id).await?;

    let record = Arc::clone(game);
    let users = engine
        .blocking(move |e| store_users(&e.store, &record))
        .await?;
    let context = ResolveContext {
        users,
        env: engine.config.host.clone(),
        runtime: command.runtime,
        install_dir: install_dir.clone(),
        prefix: command.prefix.clone(),
    };
    let fingerprint = prepare_saves(engine, game, &context, client_id, notices).await?;
    // After the snapshot, which is of the game's own files.
    let protection = game.metadata.protection.clone();
    let folder = install_dir.clone();
    overlays::apply(engine, game_id, folder, protection, bindings, notices).await?;
    processor::mount(engine, game, processed, notices).await;

    run_pre_launch(engine, &scripts, game, &install_dir, notices).await?;
    Ok(Prepared {
        command,
        context,
        fingerprint,
        scripts,
    })
}

/// Every location a snapshot covers: saves, snapshotted config and the emulator save folder.
/// `None` while the Wine or Proton prefix doesn't exist yet.
pub(crate) fn resolve_saves(
    context: &ResolveContext,
    game: &GameEntity,
    data_dir: &Path,
) -> Result<Option<Resolution>> {
    let emulator = emulator_saves::emulator_save_dir(data_dir, game.id);
    match resolve_snapshot_locations(context, game, &emulator) {
        Ok(resolution) => Ok(Some(resolution)),
        Err(SavesError::PrefixNotFound(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn build(
    engine: &Engine,
    game: &GameEntity,
    request: &LaunchRequest,
    install_dir: &Path,
) -> Result<Command> {
    let host = &engine.config.host;
    match choose(game, request, host.os, host.arch)? {
        Choice::Action(action) => action_command(action, request, install_dir),
        Choice::Rom(rom) => {
            let key = emulator_setting_key(&rom.system);
            let template: EmulatorTemplate = engine
                .store
                .setting(&key)?
                .ok_or_else(|| LaunchError::NoEmulator(rom.system.clone()))?;
            rom_command(rom, &template, request, install_dir)
        }
    }
}

/// Best effort: if a bit really is missing, starting the game says so.
fn restore_exec_bit(install_dir: &Path, executable: &Path) {
    let inside = executable.strip_prefix(install_dir).ok();
    if let Some(relative) = inside.and_then(Path::to_str) {
        let _ = lapis_fs::restore_exec_bits(install_dir, &[relative.to_owned()]);
    }
}

/// Snapshots the host's saves, then swaps the config profile in. Returns the fingerprint.
async fn prepare_saves(
    engine: &Arc<Engine>,
    game: &Arc<GameEntity>,
    context: &ResolveContext,
    client_id: Option<String>,
    notices: &mut Vec<LaunchNotice>,
) -> Result<Option<String>> {
    let (record, ctx) = (Arc::clone(game), context.clone());
    let saved = engine
        .blocking(move |e| {
            let Some(resolution) = resolve_saves(&ctx, &record, &e.data_dir)? else {
                return Ok(None);
            };
            let skipped = !resolution.skipped.is_empty();
            let session = SaveSession::new(
                &e.store,
                &e.snapshot_dir(),
                record.id,
                &e.config.device_id,
                resolution.locations,
            );
            Ok(Some((skipped, session.pre_launch(Utc::now())?)))
        })
        .await?;
    let Some((skipped_rules, launch)) = saved else {
        notices.push(LaunchNotice::PrefixNotInitialised);
        return Ok(None);
    };
    if let Some(save_id) = launch.conflict_copy {
        notices.push(LaunchNotice::ConflictCopy { save_id });
    }
    if launch.change == LaunchChange::ChangedOutside {
        notices.push(LaunchNotice::ChangedOutside);
    }
    if !launch.skipped_links.is_empty() {
        notices.push(LaunchNotice::SkippedLinks);
    }
    if skipped_rules {
        notices.push(LaunchNotice::SkippedSaveRules);
    }

    let (record, ctx) = (Arc::clone(game), context.clone());
    let _guard = engine.profiles.lock().await;
    let skipped = engine
        .blocking(move |e| {
            let device = &e.config.device_id;
            match select_profile(&record.config_profiles, device, client_id.as_deref()) {
                Some(profile) => {
                    // A profile that lists no files swaps the game's config rules.
                    let mut profile = profile.clone();
                    profile.files = profile.files_or_rules(&record.config_paths);
                    Ok(apply_profile(&ctx, &e.data_dir, record.id, &profile)?)
                }
                None => Ok(Vec::new()),
            }
        })
        .await?;
    notices.extend(
        skipped
            .into_iter()
            .map(|s| LaunchNotice::SkippedConfigSession {
                game_id: s.game_id,
                reason: s.reason,
            }),
    );
    Ok(launch.fingerprint)
}
