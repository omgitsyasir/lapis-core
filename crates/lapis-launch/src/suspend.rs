//! Suspending and resuming a running game. The processes are journaled before they are
//! frozen, so a later thaw, shutdown or start always knows what to resume.

use std::io;
use std::sync::Arc;

use chrono::Utc;
use lapis_domain::{GameState, SUSPENDED_PREFIX, SettingKey};
use lapis_store::Store;
use uuid::Uuid;

use crate::launcher::Engine;
use crate::{GameLauncher, LaunchError, LaunchEvent, ProcessMark, ProcessRunner, Result};

pub(crate) fn journal_key(game_id: Uuid) -> SettingKey<Vec<ProcessMark>> {
    SettingKey::scoped(&SUSPENDED_PREFIX, game_id)
}

fn failed(game_id: Uuid, reason: impl ToString) -> LaunchError {
    LaunchError::SuspendFailed {
        game_id,
        reason: reason.to_string(),
    }
}

/// The games with a journal.
pub(crate) fn journaled(store: &Store) -> Result<Vec<Uuid>> {
    let keys = store.setting_keys(&SUSPENDED_PREFIX, "")?;
    Ok(keys
        .iter()
        .filter_map(|key| Uuid::parse_str(key.suffix()).ok())
        .collect())
}

/// Resumes what the journal of `game_id` names, counts its playtime again and drops the
/// journal, which is kept if the processes can't be resumed. True if the game was
/// `Suspended`.
pub(crate) fn thaw(store: &Store, runner: &dyn ProcessRunner, game_id: Uuid) -> Result<bool> {
    let key = journal_key(game_id);
    let journal: Option<Vec<ProcessMark>> = store.setting(&key)?;
    if let Some(processes) = &journal {
        runner
            .resume_tree(processes)
            .map_err(|error| failed(game_id, error))?;
    }
    let resumed = store.resume_suspended(game_id, Utc::now())?;
    if journal.is_some() {
        store.remove_setting(&key)?;
    }
    Ok(resumed)
}

impl Engine {
    /// Thaws every journaled game. What fails keeps its journal for the next start.
    pub(crate) fn thaw_all(&self) {
        for game_id in journaled(&self.store).unwrap_or_default() {
            if let Ok(true) = thaw(&self.store, self.runner.as_ref(), game_id) {
                self.emit(LaunchEvent::Resumed { game_id });
            }
        }
    }

    fn suspend(&self, game_id: Uuid) -> Result<()> {
        let game = self
            .store
            .game(game_id)?
            .ok_or(LaunchError::NotRunning(game_id))?;
        match game.state {
            GameState::Suspended => return Ok(()),
            GameState::Running => {}
            _ => return Err(LaunchError::NotRunning(game_id)),
        }
        let (pid, mark) = self.process_of(game_id)?;
        let pid = pid.ok_or_else(|| failed(game_id, "its process id is unknown"))?;
        let mark = mark.ok_or(LaunchError::NotRunning(game_id))?;

        // An install that can't be looked through may hold anti-cheat.
        let install_dir = game
            .install_dir
            .as_deref()
            .ok_or_else(|| failed(game_id, "the game has no install folder"))?;
        let found =
            lapis_fs::inspect_protection(install_dir).map_err(|error| failed(game_id, error))?;
        if let Some(reason) = game.suspend_refusal(&found) {
            return Err(LaunchError::SuspendUnsupported { game_id, reason });
        }

        // Windows counts suspensions, so none may be left from before.
        thaw(&self.store, self.runner.as_ref(), game_id)?;
        self.freeze(game_id, ProcessMark { pid, mark })?;
        let recorded = self.store.suspend_running(game_id, Utc::now());
        if let Ok(true) = recorded {
            self.emit(LaunchEvent::Suspended { game_id });
            return Ok(());
        }
        // A thaw that fails keeps the journal; the first failure is the one to report.
        let _ = thaw(&self.store, self.runner.as_ref(), game_id);
        Err(recorded
            .err()
            .map_or(LaunchError::NotRunning(game_id), LaunchError::Store))
    }

    fn freeze(&self, game_id: Uuid, root: ProcessMark) -> Result<()> {
        let key = journal_key(game_id);
        let mut journaled = 0;
        let mut journal = |processes: &[ProcessMark]| {
            journaled = processes.len();
            if processes.is_empty() {
                self.store.remove_setting(&key).map(drop)
            } else {
                self.store.set_setting(&key, &processes.to_vec())
            }
            .map_err(io::Error::other)
        };
        let frozen = self.runner.suspend_tree(root.pid, root.mark, &mut journal);
        let Err(error) = frozen else {
            return Ok(());
        };
        // Anything still named couldn't be resumed: keep it for a later thaw.
        if journaled == 0 {
            let _ = self.store.remove_setting(&key);
        }
        Err(match error.kind() {
            io::ErrorKind::Unsupported => LaunchError::SuspendUnsupported {
                game_id,
                reason: "processes can't be suspended here".to_owned(),
            },
            io::ErrorKind::NotFound => LaunchError::NotRunning(game_id),
            _ => failed(game_id, error),
        })
    }

    fn resume(&self, game_id: Uuid) -> Result<()> {
        let not_running = || LaunchError::NotRunning(game_id);
        let game = self.store.game(game_id)?.ok_or_else(not_running)?;
        if !game.state.is_running() {
            return Err(not_running());
        }
        let journal: Option<Vec<ProcessMark>> = self.store.setting(&journal_key(game_id))?;
        if game.state == GameState::Running && journal.is_none() {
            // A save operation holds a game `Running` with nothing behind it.
            let started = self.live().contains_key(&game_id)
                || self
                    .store
                    .list_open_sessions()?
                    .iter()
                    .any(|s| s.game_id == game_id);
            return if started { Ok(()) } else { Err(not_running()) };
        }
        if thaw(&self.store, self.runner.as_ref(), game_id)? {
            self.emit(LaunchEvent::Resumed { game_id });
        }
        Ok(())
    }
}

impl GameLauncher {
    /// Freezes a running game and what it started, and stops counting its playtime. Does
    /// nothing if it is suspended already. A multiplayer-only game and one with kernel
    /// anti-cheat are refused.
    pub async fn suspend(&self, game_id: Uuid) -> Result<()> {
        self.suspension(move |e| e.suspend(game_id)).await
    }

    /// Lets a suspended game run again. Does nothing if it is running already.
    pub async fn resume(&self, game_id: Uuid) -> Result<()> {
        self.suspension(move |e| e.resume(game_id)).await
    }

    /// Runs `work` with no other freeze, thaw or run record in between.
    async fn suspension(
        &self,
        work: impl FnOnce(&Engine) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        let permit = self.engine.enter()?;
        let lock = Arc::clone(&self.engine.suspension).lock_owned().await;
        self.engine
            .blocking(move |e| {
                let _held = (permit, lock);
                work(e)
            })
            .await
    }
}

#[cfg(test)]
#[path = "suspend_support_tests.rs"]
mod support;

#[cfg(test)]
#[path = "suspend_tests.rs"]
mod tests;
