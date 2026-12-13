//! Starting and stopping games.

use lapis_domain::{DiagnosticLevel, DiagnosticSource};
use lapis_launch::{LaunchNotice, LaunchRequest};
use uuid::Uuid;

use crate::diagnostics::entry;
use crate::engine::Inner;
use crate::notices::{notice_entries, script_failure};
use crate::{EngineError, EngineEvent, LapisEngine, LaunchRequestDto, LaunchResult, Result};

impl LapisEngine {
    /// Starts a game. [`EngineEvent::GameExited`] reports how it ends.
    pub async fn launch(&self, request: LaunchRequestDto) -> Result<LaunchResult> {
        self.run(|inner| async move {
            let request = LaunchRequest::from(request);
            let game_id = request.game_id;
            let compat = request.compat.iter().flat_map(|c| c.env.values().cloned());
            inner.log.hide_compat(game_id, compat);
            match inner.launcher.launch(request).await {
                Ok(handle) => {
                    report_conflicts(&inner, game_id, &handle.notices);
                    let noticed = notice_entries(game_id, &handle.notices);
                    inner.log.record(noticed).await;
                    Ok(LaunchResult {
                        session_id: handle.session_id,
                        pid: handle.pid,
                        notices: handle.notices,
                    })
                }
                Err(failure) => {
                    report_conflicts(&inner, game_id, &failure.notices);
                    let mut noticed = notice_entries(game_id, &failure.notices);
                    let scripted = script_failure(game_id, &failure.error);
                    let error = EngineError::from(failure);
                    noticed.push(scripted.unwrap_or_else(|| {
                        entry(
                            DiagnosticLevel::Error,
                            DiagnosticSource::Launch,
                            error.code,
                            &error.message,
                            Some(game_id),
                        )
                    }));
                    inner.log.record(noticed).await;
                    Err(error)
                }
            }
        })
        .await
    }

    /// Kills a running or suspended game and what it started.
    pub async fn stop(&self, game_id: Uuid) -> Result<()> {
        self.run(|inner| async move { Ok(inner.launcher.stop(game_id).await?) })
            .await
    }

    /// Ends the run of a game an earlier engine started **without killing anything**, for one
    /// that reads as `Running` but isn't, or that shouldn't be waited for. Its playtime is
    /// estimated and the game is `Installed` again, so it can be launched anew. A game this
    /// engine started is refused with `game.running`: [`stop`](Self::stop) it.
    pub async fn forget_run(&self, game_id: Uuid) -> Result<()> {
        self.run(|inner| async move { Ok(inner.launcher.forget_run(game_id).await?) })
            .await
    }

    /// Freezes a running game and what it started; the time it stays frozen is not played
    /// time. Does nothing if it is suspended already. A multiplayer-only game and one with
    /// kernel anti-cheat are refused. The engine grabs no hotkey: that is the host's.
    pub async fn suspend_game(&self, game_id: Uuid) -> Result<()> {
        self.run(|inner| async move { Ok(inner.launcher.suspend(game_id).await?) })
            .await
    }

    /// Lets a suspended game run again. Does nothing if it is running already.
    pub async fn resume_game(&self, game_id: Uuid) -> Result<()> {
        self.run(|inner| async move { Ok(inner.launcher.resume(game_id).await?) })
            .await
    }
}

fn report_conflicts(inner: &Inner, game_id: Uuid, notices: &[LaunchNotice]) {
    for event in EngineEvent::conflicts_in(game_id, notices) {
        inner.publish(event);
    }
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
