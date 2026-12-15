//! The program that runs beside a game: whichever package provides `companion:hud`.

use std::path::{Path, PathBuf};

use lapis_domain::ConnectivityState;

use crate::host::data_folder;
use crate::{ExtensionError, ExtensionManager, Result, SidecarTarget};

const HUD: &str = "companion:hud";

/// What to start as the companion.
#[derive(Clone, PartialEq, Eq)]
pub struct CompanionStart {
    pub target: SidecarTarget,
    /// Its data folder, created.
    pub data_dir: PathBuf,
    /// `<data_dir>/.lapis/extension-config.json`, written.
    pub config_file: PathBuf,
    /// Its stored secrets as a JSON object; `None` when there are none or the keychain
    /// couldn't be read.
    pub secrets: Option<String>,
}

impl std::fmt::Debug for CompanionStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompanionStart")
            .field("target", &self.target)
            .field("data_dir", &self.data_dir)
            .field("config_file", &self.config_file)
            .field("secrets", &self.secrets.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

impl ExtensionManager {
    /// Whether a usable package provides the HUD. It hashes no files, so
    /// [`companion_target`](Self::companion_target) may still refuse it.
    pub fn companion_installed(&self, connectivity: &ConnectivityState) -> bool {
        self.registry(connectivity)
            .is_ok_and(|registry| registry.find(HUD).is_some())
    }

    /// Verifies the HUD's package and returns what to start, with its data folder under
    /// `data_root`, its config file written there, and its secrets. `None` when no usable
    /// package provides it. A keychain that can't be read only leaves the secrets out (and
    /// warns once).
    pub fn companion_target(
        &self,
        connectivity: &ConnectivityState,
        data_root: &Path,
    ) -> Result<Option<CompanionStart>> {
        if self.registry(connectivity)?.find(HUD).is_none() {
            return Ok(None);
        }
        let target = self.sidecar_target(HUD, connectivity)?;
        let data_dir =
            data_folder(data_root, &target).map_err(|error| ExtensionError::NotUsable {
                id: target.extension_id.clone(),
                reason: error.message,
            })?;
        let config_file = self.write_config_file(&target.extension_id, &data_dir)?;
        let secrets = self.start_secrets(&target.extension_id)?;
        Ok(Some(CompanionStart {
            target,
            data_dir,
            config_file,
            secrets,
        }))
    }
}

#[cfg(test)]
#[path = "companion_tests.rs"]
mod tests;
