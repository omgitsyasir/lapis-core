//! Which overlay packs go on a game, and putting them there for the launcher.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use lapis_domain::{
    ExtensionKind, InstalledExtension, OverlayBinding, OverlayManifest, ProtectionInfo,
    overlay_bindings_key,
};
use lapis_extensions::{ExtensionError, ExtensionManager, SidecarHost};
use lapis_fs::OverlayFile;
use lapis_launch::{OverlayApplier, OverlayRefusal, PrepareFuture, PrepareRequest};
use lapis_store::{Store, StoreError};
use uuid::Uuid;

use crate::engine::Inner;
use crate::error::LibraryError;
use crate::{EngineError, LapisEngine, Result};

const MAX_EXTRA_FILES: usize = 64;
const MAX_EXTRA_BYTES: usize = 256 * 1024;

/// The launcher's applier: the packs the extension manager trusts, and their `prepare`
/// run by the sidecar host.
#[derive(Debug)]
pub(crate) struct ManagerOverlays {
    pub manager: Arc<ExtensionManager>,
    pub sidecars: Arc<SidecarHost>,
    pub store: Arc<Store>,
    pub data_dir: PathBuf,
}

impl OverlayApplier for ManagerOverlays {
    fn apply(
        &self,
        game_root: &Path,
        binding: &OverlayBinding,
        protection: &ProtectionInfo,
        now: DateTime<Utc>,
    ) -> std::result::Result<OverlayManifest, OverlayRefusal> {
        self.apply_prepared(game_root, binding, protection, now, &[])
    }

    fn prepare<'a>(&'a self, request: PrepareRequest<'a>) -> PrepareFuture<'a> {
        Box::pin(self.run_prepare(request))
    }

    /// The prepared files are hashed again here, as they are handed to the overlay: what it
    /// writes must match that.
    fn apply_prepared(
        &self,
        game_root: &Path,
        binding: &OverlayBinding,
        protection: &ProtectionInfo,
        now: DateTime<Utc>,
        prepared: &[OverlayFile],
    ) -> std::result::Result<OverlayManifest, OverlayRefusal> {
        let prepared = crate::overlay_prepare::hashed(prepared)?;
        self.manager
            .apply_overlay_prepared(binding, game_root, protection, now, &prepared)
            .map_err(refusal)
    }

    /// The D5 detection: no dedicated emulator kind exists, so an emulator is an overlay
    /// extension named `lapis-emu-*` or providing `overlay:emu-*`.
    fn is_emulator(&self, binding: &OverlayBinding) -> bool {
        let Ok(installed) = self.manager.list() else {
            return false;
        };
        let named = installed
            .iter()
            .find(|e| e.id.eq_ignore_ascii_case(&binding.extension_id));
        named.is_some_and(is_emulator)
    }
}

/// What the launcher is told about an extension error.
pub(crate) fn refusal(error: ExtensionError) -> OverlayRefusal {
    let EngineError { code, message, .. } = error.into();
    OverlayRefusal { code, message }
}

/// Whether an installed extension is a storefront emulator.
pub(crate) fn is_emulator(extension: &InstalledExtension) -> bool {
    let starts = |text: &str, prefix: &str| {
        text.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    };
    extension.kind == ExtensionKind::Overlay
        && (starts(&extension.id, "lapis-emu-")
            || extension.provides.iter().any(|p| starts(p, "overlay:emu-")))
}

impl LapisEngine {
    /// Sets the overlay packs applied to the game, in this order, for the length of each
    /// launch; an empty list removes them. Takes effect at the next launch, which is also
    /// when integrity, enablement and the game's protection are checked. What an
    /// engine that stopped mid-run left applied is removed at the next
    /// [`open`](Self::open).
    pub async fn set_game_overlays(&self, id: Uuid, bindings: Vec<OverlayBinding>) -> Result<()> {
        self.blocking(move |inner| set(inner, id, &bindings)).await
    }

    /// What [`set_game_overlays`](Self::set_game_overlays) stored for the game.
    pub async fn game_overlays(&self, id: Uuid) -> Result<Vec<OverlayBinding>> {
        self.blocking(move |inner| {
            let stored = inner.store.setting(&overlay_bindings_key(id))?;
            Ok(stored.unwrap_or_default())
        })
        .await
    }
}

fn set(inner: &Inner, id: Uuid, bindings: &[OverlayBinding]) -> Result<()> {
    let key = overlay_bindings_key(id);
    if bindings.is_empty() {
        inner.store.remove_setting(&key)?;
        return Ok(());
    }
    if inner.store.game(id)?.is_none() {
        let id = id.to_string();
        return Err(StoreError::NotFound { entity: "game", id }.into());
    }
    let installed = inner.manager.list()?;
    for binding in bindings {
        let named = &binding.extension_id;
        let found = installed.iter().find(|e| e.id.eq_ignore_ascii_case(named));
        match found {
            None => return Err(ExtensionError::NotFound(named.clone()).into()),
            Some(e) if e.kind != ExtensionKind::Overlay => {
                return Err(ExtensionError::NotAnOverlay(named.clone()).into());
            }
            Some(_) => {}
        }
    }
    check(bindings)?;
    Ok(inner.store.set_setting(&key, &bindings.to_vec())?)
}

/// The bounds and paths of the bindings themselves.
fn check(bindings: &[OverlayBinding]) -> Result<(), LibraryError> {
    let fail = |reason: String| Err(LibraryError::InvalidBinding(reason));
    let (mut ids, mut paths) = (HashSet::new(), HashSet::new());
    for binding in bindings {
        if !ids.insert(binding.extension_id.to_lowercase()) {
            return fail(format!("'{}' is bound twice", binding.extension_id));
        }
        if binding.extra_files.len() > MAX_EXTRA_FILES {
            return fail("a binding has more than 64 extra files".to_owned());
        }
        for file in &binding.extra_files {
            let path = lapis_fs::safe_overlay_path(&file.path)
                .map_err(|error| LibraryError::InvalidBinding(error.to_string()))?;
            if file.text.len() > MAX_EXTRA_BYTES {
                return fail(format!("'{path}' is larger than 256 KiB"));
            }
            if !paths.insert(path.to_lowercase()) {
                return fail(format!("'{path}' is written twice"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "overlays_tests.rs"]
mod tests;
