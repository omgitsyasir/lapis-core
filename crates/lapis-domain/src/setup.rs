use serde::{Deserialize, Serialize};

use crate::{GameEntity, GameState};

/// Whether a game can be launched here, as clients show it. Derived, never stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SetupStatus {
    /// No files to run: not on this computer, or a transfer is still in progress.
    #[default]
    NotInstalled,
    /// The folder is recorded but there is nothing to launch until the game is set up
    /// or repaired; `state` and `stateDetail` say why.
    NeedsSetup,
    /// It has something to run, or it is running.
    Ready,
}

impl SetupStatus {
    /// Pure: the same game always gives the same answer.
    pub fn of(game: &GameEntity) -> Self {
        use GameState::*;

        if !game.is_installed_here() {
            return Self::NotInstalled;
        }
        match game.state {
            Catalog | Available | Queued | Transferring => Self::NotInstalled,
            Running | Suspended => Self::Ready,
            Installed if !game.actions.is_empty() || !game.roms.is_empty() => Self::Ready,
            Installed | Staged | Broken => Self::NeedsSetup,
        }
    }
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
