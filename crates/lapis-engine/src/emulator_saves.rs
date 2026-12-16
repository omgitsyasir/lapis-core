//! Where the saves of emulated games live.

use std::path::PathBuf;

use lapis_domain::{EmulatorSaves, emulator_saves_key};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::library_error::game_not_found;
use crate::{LapisEngine, Result};

/// A game's folder for emulated saves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorSaveDir {
    pub path: PathBuf,
    /// Whether the folder is there yet; the first launch with an emulator makes it.
    pub exists: bool,
    /// Whether a launch uses it.
    pub mode: EmulatorSaves,
}

impl LapisEngine {
    /// Whether emulated games keep their saves in a folder of their own (the default) or
    /// in the emulator's shared location.
    pub async fn emulator_saves_mode(&self) -> Result<EmulatorSaves> {
        self.blocking(|inner| {
            let stored = inner.store.setting(&emulator_saves_key())?;
            Ok(stored.unwrap_or_default())
        })
        .await
    }

    /// Takes effect at the next launch.
    pub async fn set_emulator_saves_mode(&self, mode: EmulatorSaves) -> Result<()> {
        self.blocking(move |inner| Ok(inner.store.set_setting(&emulator_saves_key(), &mode)?))
            .await
    }

    /// Where the game's emulated saves are. The folder is not created.
    ///
    /// Not part of save snapshots yet. Snapshot locations are rule-keyed so that a restore
    /// on another device finds them; a folder outside the rules needs a rule spelling and
    /// restore support first. That is a follow-up.
    pub async fn emulator_save_dir(&self, id: Uuid) -> Result<EmulatorSaveDir> {
        let mode = self.emulator_saves_mode().await?;
        self.blocking(move |inner| {
            if inner.store.game(id)?.is_none() {
                return Err(game_not_found(id).into());
            }
            let path = lapis_launch::emulator_save_dir(&inner.data_dir, id);
            let exists = path.is_dir();
            Ok(EmulatorSaveDir { path, exists, mode })
        })
        .await
    }
}

#[cfg(test)]
#[path = "emulator_saves_tests.rs"]
mod tests;
