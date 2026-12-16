//! The processes of a live run, and which games are live (Since 0.1.0-beta.10).

use uuid::Uuid;

use crate::control::LiveProcess;
use crate::launcher::Engine;
use crate::{GameLauncher, LaunchError, Result};

impl Engine {
    fn run_pids(&self, game_id: Uuid) -> Result<Vec<u32>> {
        let (pid, mark) = match self.process_of(game_id) {
            Ok(found) => found,
            // Not up yet: there is nothing to list.
            Err(LaunchError::StillStarting(_)) => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let Some(pid) = pid else {
            return Ok(Vec::new());
        };
        match self.runner.tree_pids(pid, mark) {
            Ok(pids) => Ok(pids),
            // A runner that can't look at a tree still knows the root.
            Err(error) if error.kind() == std::io::ErrorKind::Unsupported => Ok(vec![pid]),
            // The run is ending, and its exit follows.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(LaunchError::Io(error)),
        }
    }
}

impl GameLauncher {
    /// The processes the engine tracks for the run of `game_id`: the launched process first,
    /// then what it started, parents before children. Empty while the game is still starting
    /// and when the run is already ending. Fails with [`LaunchError::NotRunning`] for a game
    /// that is not running. Since 0.1.0-beta.10.
    pub async fn run_pids(&self, game_id: Uuid) -> Result<Vec<u32>> {
        let permit = self.engine.enter()?;
        self.engine
            .blocking(move |e| {
                let _permit = permit;
                e.run_pids(game_id)
            })
            .await
    }

    /// The games with a live run that has a process, in id order. Since 0.1.0-beta.10.
    pub fn live_games(&self) -> Vec<Uuid> {
        let live = self.engine.live();
        live.iter()
            .filter(|(_, run)| matches!(run, Some(LiveProcess { .. })))
            .map(|(game_id, _)| *game_id)
            .collect()
    }
}

#[cfg(test)]
#[path = "run_pids_tests.rs"]
mod tests;
