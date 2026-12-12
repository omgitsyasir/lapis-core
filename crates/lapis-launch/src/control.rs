//! Controlling a launcher from outside a run: its events, stopping a game and shutting down
//! without killing games.

use std::collections::BTreeMap;
use std::sync::{Arc, MutexGuard, PoisonError};

use tokio::sync::{OwnedRwLockReadGuard, broadcast};
use uuid::Uuid;

use crate::launcher::Engine;
use crate::{GameLauncher, LaunchError, LaunchEvent, Result, liveness};

/// Held by a task for as long as it may touch the store or the data folder.
pub(crate) type Permit = OwnedRwLockReadGuard<()>;

#[derive(Debug, Clone, Copy)]
pub(crate) struct LiveProcess {
    pub pid: Option<u32>,
    pub mark: Option<u64>,
}

/// The runs this launcher started, by game; `None` until there is a process.
pub(crate) type Live = BTreeMap<Uuid, Option<LiveProcess>>;

impl Engine {
    /// Refused once shutdown has begun.
    pub(crate) fn enter(&self) -> Result<Permit> {
        let permit = Arc::clone(&self.gate)
            .try_read_owned()
            .map_err(|_| LaunchError::ShuttingDown)?;
        if *self.closing.borrow() {
            return Err(LaunchError::ShuttingDown);
        }
        Ok(permit)
    }

    /// Resolves once shutdown has begun: the time to let go of games still running.
    pub(crate) async fn closed(&self) {
        // The sender lives as long as `self`, so this can't fail.
        let _ = self.closing.subscribe().wait_for(|closing| *closing).await;
    }

    pub(crate) fn live(&self) -> MutexGuard<'_, Live> {
        // Every change is a single insert or remove, so a poisoned map is still sound.
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn emit(&self, event: LaunchEvent) {
        // Nobody listening is fine.
        let _ = self.events.send(event);
    }

    /// The process of a running game and its start mark.
    pub(crate) fn process_of(&self, game_id: Uuid) -> Result<(Option<u32>, Option<u64>)> {
        let run = self.live().get(&game_id).copied();
        Ok(match run {
            Some(None) => return Err(LaunchError::StillStarting(game_id)),
            // No mark means it was already gone when looked at; its PID may be reused.
            Some(Some(LiveProcess {
                pid: Some(_),
                mark: None,
            })) => return Err(LaunchError::NotRunning(game_id)),
            Some(Some(process)) => (process.pid, process.mark),
            // Started by an earlier engine: its open session says what to look for.
            None => {
                let open = self.store.list_open_sessions()?;
                let session = open
                    .iter()
                    .filter(|s| s.game_id == game_id)
                    .find(|s| {
                        // Without a mark, any process that reused the PID would pass.
                        s.process_started.is_some()
                            && s.pid
                                .is_some_and(|pid| liveness::is_alive(pid, s.process_started))
                    })
                    .ok_or(LaunchError::NotRunning(game_id))?;
                (session.pid, session.process_started)
            }
        })
    }

    fn stop(&self, game_id: Uuid) -> Result<()> {
        let (pid, mark) = self.process_of(game_id)?;
        let failed = |reason: String| LaunchError::StopFailed { game_id, reason };
        let pid = pid.ok_or_else(|| failed("its process id is unknown".to_owned()))?;
        // Right before the kill, so a reused PID is never hit.
        if !liveness::is_alive(pid, mark) {
            return Err(LaunchError::NotRunning(game_id));
        }
        self.runner
            .kill_tree(pid)
            .map_err(|error| failed(error.to_string()))
    }
}

impl GameLauncher {
    /// Events from now on. A receiver that falls far behind loses the oldest.
    pub fn subscribe(&self) -> broadcast::Receiver<LaunchEvent> {
        self.engine.events.subscribe()
    }

    /// Kills a running or suspended game and what it started. Returns once the kill is issued; the game
    /// is cleaned up after as if it had exited by itself.
    pub async fn stop(&self, game_id: Uuid) -> Result<()> {
        let permit = self.engine.enter()?;
        self.engine
            .blocking(move |e| {
                let _permit = permit;
                e.stop(game_id)
            })
            .await
    }

    /// Lets go of running games, leaving them to run; the next engine picks them up. Waits
    /// for launches, save operations and the clean-up of games already seen to exit, then
    /// resumes suspended games. Once it returns, this launcher and its clones no longer use
    /// the store or the data folder.
    pub async fn shutdown(&self) {
        self.engine.closing.send_replace(true);
        let _all_done = self.engine.gate.write().await;
        // Nothing stays frozen with no engine to resume it. It can only fail by panicking.
        let _ = self
            .engine
            .blocking(|e| {
                e.thaw_all();
                Ok(())
            })
            .await;
    }
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
