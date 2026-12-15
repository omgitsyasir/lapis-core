//! The program that runs beside a game: whichever package provides `companion:hud`.

use std::path::{Path, PathBuf};

use lapis_domain::ConnectivityState;

use crate::host::data_folder;
use crate::{ExtensionError, ExtensionManager, Result, SidecarTarget};

const HUD: &str = "companion:hud";

impl ExtensionManager {
    /// Whether a usable package provides the HUD. It hashes no files, so
    /// [`companion_target`](Self::companion_target) may still refuse it.
    pub fn companion_installed(&self, connectivity: &ConnectivityState) -> bool {
        self.registry(connectivity)
            .is_ok_and(|registry| registry.find(HUD).is_some())
    }

    /// Verifies the HUD's package and returns what to start, with its data folder under
    /// `data_root` and its `config.json` written there. `None` when no usable package
    /// provides it.
    pub fn companion_target(
        &self,
        connectivity: &ConnectivityState,
        data_root: &Path,
    ) -> Result<Option<(SidecarTarget, PathBuf)>> {
        if self.registry(connectivity)?.find(HUD).is_none() {
            return Ok(None);
        }
        let target = self.sidecar_target(HUD, connectivity)?;
        let data_dir =
            data_folder(data_root, &target).map_err(|error| ExtensionError::NotUsable {
                id: target.extension_id.clone(),
                reason: error.message,
            })?;
        self.write_config_file(&target.extension_id, &data_dir)?;
        Ok(Some((target, data_dir)))
    }
}

#[cfg(test)]
#[path = "companion_tests.rs"]
mod tests;
