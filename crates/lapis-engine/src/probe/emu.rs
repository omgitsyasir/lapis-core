//! Whether a storefront emulator would be applied to a game.

use lapis_domain::{OverlayBinding, overlay_bindings_key};
use uuid::Uuid;

use crate::Result;
use crate::engine::Inner;
use crate::overlays::is_emulator;

/// True when the game has a stored overlay binding naming an installed, enabled, usable
/// emulator extension.
pub(crate) fn has_enabled_emulator(inner: &Inner, game_id: Uuid) -> Result<bool> {
    let bindings: Vec<OverlayBinding> = inner
        .store
        .setting(&overlay_bindings_key(game_id))?
        .unwrap_or_default();
    if bindings.is_empty() {
        return Ok(false);
    }
    let installed = inner.manager.list()?;
    Ok(bindings.iter().any(|binding| {
        installed.iter().any(|extension| {
            extension.id.eq_ignore_ascii_case(&binding.extension_id)
                && extension.enabled
                && extension.problem.is_none()
                && is_emulator(extension)
        })
    }))
}
