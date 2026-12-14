//! Lays the processed executable over the game for the length of a launch, as the
//! `lapis-exe-processor` layer of `lapis-fs`. The layer goes through the same journaled
//! mechanism as any overlay, so exit and crash recovery take it off with the others.

use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use lapis_domain::{
    GameEntity, PROCESSOR_PROVIDER, ProcessorRecord, ProcessorStatus, default_processor_exe,
};
use lapis_fs::{FsError, OverlayFile, OverlayRequest, OverlaySource};

use crate::launcher::Engine;
use crate::overlays::layer;
use crate::{LaunchNotice, Result};

/// A refusal that leaves the original executable in place.
struct Skip {
    code: &'static str,
    reason: String,
}

fn skip(code: &'static str, reason: impl Into<String>) -> Skip {
    Skip {
        code,
        reason: reason.into(),
    }
}

/// Mounts the cached result of `record`, which the launch's run just made or found to be
/// for the executable as it is: the folder was stripped before that, so it was the original.
/// Never fails the launch: a refusal becomes a notice and the original runs.
pub(crate) async fn mount(
    engine: &Arc<Engine>,
    game: &Arc<GameEntity>,
    record: Option<ProcessorRecord>,
    notices: &mut Vec<LaunchNotice>,
) {
    let Some(record) = record.filter(|r| r.status == ProcessorStatus::Applied) else {
        return;
    };
    let game = Arc::clone(game);
    let done = engine
        .blocking(move |e| Ok(mount_now(e, &game, &record)))
        .await;
    let refused = match done {
        Ok(Ok(())) => return,
        Ok(Err(refusal)) => refusal,
        Err(error) => skip("processor.mountFailed", error.to_string()),
    };
    notices.push(LaunchNotice::ProcessorSkipped {
        code: refused.code.to_owned(),
        reason: refused.reason,
    });
}

fn mount_now(
    e: &Engine,
    game: &GameEntity,
    record: &ProcessorRecord,
) -> std::result::Result<(), Skip> {
    let failed = |error: &dyn std::fmt::Display| skip("processor.mountFailed", error.to_string());
    let output: PathBuf = record
        .output_path
        .clone()
        .filter(|p| p.is_file())
        .ok_or_else(|| skip("processor.mountFailed", "the cached result is missing"))?;
    let install_dir = game
        .install_dir
        .clone()
        .ok_or_else(|| skip("processor.mountFailed", "the game has no install folder"))?;
    let relative = game
        .processor
        .exe
        .clone()
        .or_else(|| default_processor_exe(game))
        .ok_or_else(|| skip("processor.mountFailed", "the game has no executable"))?;
    let relative = lapis_fs::safe_relative_path(&relative).map_err(|error| failed(&error))?;
    let version = lapis_fs::sha256_file(&output).map_err(|error| failed(&error))?;
    let request = OverlayRequest {
        provider: PROCESSOR_PROVIDER.to_owned(),
        version: Some(version.chars().take(12).collect()),
        files: vec![OverlayFile {
            path: relative,
            source: OverlaySource::File(output),
        }],
        protection: game.metadata.protection.clone(),
        confirmed: true,
        applied_at: Utc::now(),
    };
    let manifest = lapis_fs::apply_overlay(&install_dir, &request).map_err(|error| {
        let code = match error {
            FsError::ProtectedTitle { .. } => "processor.protected",
            FsError::PathOwned { .. } => "processor.pathOwned",
            _ => "processor.mountFailed",
        };
        skip(code, error.to_string())
    })?;
    record_layer(e, game, manifest).map_err(|error| failed(&error))
}

/// Adds the layer to what the game's overlay state lists, after the ones already there.
fn record_layer(
    e: &Engine,
    game: &GameEntity,
    manifest: lapis_domain::OverlayManifest,
) -> Result<()> {
    let mut state = e
        .store
        .game(game.id)?
        .map(|g| g.overlay)
        .unwrap_or_default();
    state.layers.push(layer(manifest));
    Ok(e.store.set_overlay(game.id, &state)?)
}

/// The run a launch makes before it starts the game: `None` when the processor is off or
/// could not be consulted; either way the launch goes on, and says so when it matters.
pub(crate) async fn before_launch(
    engine: &Arc<Engine>,
    game: &GameEntity,
    notices: &mut Vec<LaunchNotice>,
) -> Option<ProcessorRecord> {
    if !game.processor.enabled {
        return None;
    }
    let skipped = |reason: String| LaunchNotice::ProcessorSkipped {
        code: "processor.failed".to_owned(),
        reason,
    };
    match super::run(engine, game.id, super::ProcessorTrigger::Launch).await {
        Ok(Some(record)) if record.status == ProcessorStatus::Failed => {
            notices.push(skipped(record.message.clone().unwrap_or_default()));
            Some(record)
        }
        Ok(record) => record,
        Err(error) => {
            notices.push(skipped(error.to_string()));
            None
        }
    }
}
