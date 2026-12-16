//! Overlay packs for the length of a launch. A marker setting is written before the first
//! one goes on and dropped once they are all off, so that a stop in between leaves a note
//! of where to clean up.

use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use lapis_domain::{
    OVERLAY_MARKER_PREFIX, OverlayBinding, OverlayFileChange, OverlayLayer, OverlayManifest,
    OverlayState, ProtectionInfo, SettingKey, overlay_bindings_key,
};
use lapis_fs::{FsError, OverlayFile};
use lapis_store::Store;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::launcher::Engine;
use crate::overlays_prepare::{Staged, prepare_all, remove_staging};
use crate::{LaunchError, LaunchNotice, Result};

/// What [`OverlayApplier::prepare`] returns.
pub type PrepareFuture<'a> =
    Pin<Box<dyn Future<Output = std::result::Result<PrepareOutcome, OverlayRefusal>> + Send + 'a>>;

/// One binding to prepare before a launch.
#[derive(Debug, Clone, Copy)]
pub struct PrepareRequest<'a> {
    pub game_id: Uuid,
    pub install_dir: &'a Path,
    pub binding: &'a OverlayBinding,
}

/// What preparing a binding gave.
#[derive(Debug, Default)]
pub struct PrepareOutcome {
    /// Laid over the game with the binding's pack, recorded with its layer.
    pub files: Vec<OverlayFile>,
    /// Removed once the overlays are on, or the launch has failed.
    pub staging_dir: Option<PathBuf>,
    /// The prepare failed but may be skipped: the launch goes on without its files and
    /// notes this.
    pub skipped: Option<OverlayRefusal>,
}

/// Puts overlay packs on a game. The host supplies it, so that the launcher needs to know
/// nothing about where packs come from.
pub trait OverlayApplier: fmt::Debug + Send + Sync {
    /// Applies the binding's pack and extra files to the game in `game_root`. A failure
    /// leaves that pack off; the launcher takes off what went on before. Blocking.
    fn apply(
        &self,
        game_root: &Path,
        binding: &OverlayBinding,
        protection: &ProtectionInfo,
        now: DateTime<Utc>,
    ) -> std::result::Result<OverlayManifest, OverlayRefusal>;

    /// Whether the binding's extension is a storefront emulator, which gets a save folder
    /// of its own per game.
    fn is_emulator(&self, _binding: &OverlayBinding) -> bool {
        false
    }

    /// Runs whatever the binding's pack does before each launch, and returns the files it
    /// made. A refusal stops the launch before any pack goes on. Nothing by default.
    fn prepare<'a>(&'a self, _request: PrepareRequest<'a>) -> PrepareFuture<'a> {
        Box::pin(async { Ok(PrepareOutcome::default()) })
    }

    /// [`apply`](Self::apply), with the files [`prepare`](Self::prepare) made laid over
    /// the game too. Blocking. By default they are ignored.
    fn apply_prepared(
        &self,
        game_root: &Path,
        binding: &OverlayBinding,
        protection: &ProtectionInfo,
        now: DateTime<Utc>,
        _prepared: &[OverlayFile],
    ) -> std::result::Result<OverlayManifest, OverlayRefusal> {
        self.apply(game_root, binding, protection, now)
    }
}

/// Why a pack wasn't applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayRefusal {
    /// Stable and machine-readable.
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Marker {
    pub install_dir: PathBuf,
}

pub(crate) fn marker_key(game_id: Uuid) -> SettingKey<Marker> {
    SettingKey::scoped(&OVERLAY_MARKER_PREFIX, game_id)
}

/// Takes every overlay off the folder the game's marker names, and off the folder the game is
/// in now if it has moved, then drops the marker. Returns whether there was one. A failure
/// keeps it, for the next attempt.
pub(crate) fn strip(store: &Store, game_id: Uuid) -> Result<bool> {
    let key = marker_key(game_id);
    let Some(marker) = store.setting(&key)? else {
        return Ok(false);
    };
    let game = store.game(game_id)?;
    let current = game.as_ref().and_then(|g| g.install_dir.as_deref());
    match lapis_fs::strip_all(&marker.install_dir) {
        Ok(()) => {}
        // A folder the game has left can't be cleaned, and mustn't block it for good.
        Err(FsError::MissingRoot(_)) if current != Some(marker.install_dir.as_path()) => {}
        Err(error) => return Err(error.into()),
    }
    // A folder that was renamed while overlaid took the overlay with it.
    if let Some(dir) = current.filter(|dir| *dir != marker.install_dir && dir.is_dir()) {
        lapis_fs::strip_all(dir)?;
    }
    if game.is_some() {
        store.clear_overlay(game_id)?;
    }
    store.remove_setting(&key)?;
    Ok(true)
}

/// Before a launch: strips what an earlier run left, then returns what is to be applied,
/// with the marker already written. `keep_marker` writes it (and strips overlays put on by
/// hand) even when there are no bindings, for a layer that goes on later.
pub(crate) fn prepare(
    store: &Store,
    game_id: Uuid,
    install_dir: &Path,
    keep_marker: bool,
) -> Result<Vec<OverlayBinding>> {
    strip(store, game_id)?;
    let bindings: Vec<OverlayBinding> = store
        .setting(&overlay_bindings_key(game_id))?
        .unwrap_or_default();
    if !bindings.is_empty() || keep_marker {
        let marker = Marker {
            install_dir: install_dir.to_path_buf(),
        };
        store.set_setting(&marker_key(game_id), &marker)?;
        // Overlays put on by hand, which no marker named.
        lapis_fs::strip_all(install_dir)?;
        store.clear_overlay(game_id)?;
    }
    Ok(bindings)
}

/// Prepares `bindings` in order, then applies them in order and records the layers. Stops
/// at the first that fails; what prepare staged is removed either way.
pub(crate) async fn apply(
    engine: &Arc<Engine>,
    game_id: Uuid,
    install_dir: PathBuf,
    protection: ProtectionInfo,
    bindings: Vec<OverlayBinding>,
    notices: &mut Vec<LaunchNotice>,
) -> Result<()> {
    if bindings.is_empty() {
        return Ok(());
    }
    let mut staged = Staged::default();
    let prepared = prepare_all(
        engine,
        game_id,
        &install_dir,
        &bindings,
        &mut staged,
        notices,
    );
    let result = match prepared.await {
        Ok(()) => {
            let files = std::mem::take(&mut staged.files);
            apply_all(engine, game_id, install_dir, protection, bindings, files).await
        }
        Err(error) => Err(error),
    };
    remove_staging(engine, staged.dirs).await;
    result
}

async fn apply_all(
    engine: &Arc<Engine>,
    game_id: Uuid,
    install_dir: PathBuf,
    protection: ProtectionInfo,
    bindings: Vec<OverlayBinding>,
    prepared: Vec<Vec<OverlayFile>>,
) -> Result<()> {
    engine
        .blocking(move |e| {
            let now = Utc::now();
            let mut layers = Vec::new();
            for (binding, files) in bindings.iter().zip(&prepared) {
                let manifest = e
                    .overlays
                    .apply_prepared(&install_dir, binding, &protection, now, files)
                    .map_err(|refusal| refused(binding, refusal))?;
                layers.push(layer(manifest));
            }
            Ok(e.store.set_overlay(game_id, &OverlayState { layers })?)
        })
        .await
}

pub(crate) fn refused(binding: &OverlayBinding, refusal: OverlayRefusal) -> LaunchError {
    LaunchError::Overlay {
        extension_id: binding.extension_id.clone(),
        code: refusal.code,
        message: refusal.message,
    }
}

pub(crate) fn layer(manifest: OverlayManifest) -> OverlayLayer {
    let tree_hash = lapis_fs::overlay_tree_hash(&manifest);
    let files = manifest
        .files
        .into_iter()
        .map(|record| OverlayFileChange {
            relative_path: record.path,
            replaces_original: record.replaced,
        })
        .collect();
    OverlayLayer {
        provider_key: manifest.provider,
        version: manifest.version,
        tree_hash: Some(tree_hash),
        applied_at: manifest.applied_at,
        files,
    }
}

#[cfg(test)]
#[path = "overlays_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "overlays_prepare_tests.rs"]
mod prepare_tests;
