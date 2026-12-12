//! Starting and stopping games.

use lapis_launch::{LaunchNotice, LaunchRequest};
use uuid::Uuid;

use crate::engine::Inner;
use crate::{EngineEvent, LapisEngine, LaunchRequestDto, LaunchResult, Result};

impl LapisEngine {
    /// Starts a game. [`EngineEvent::GameExited`] reports how it ends.
    pub async fn launch(&self, request: LaunchRequestDto) -> Result<LaunchResult> {
        self.run(|inner| async move {
            let request = LaunchRequest::from(request);
            let game_id = request.game_id;
            match inner.launcher.launch(request).await {
                Ok(handle) => {
                    report_conflicts(&inner, game_id, &handle.notices);
                    Ok(LaunchResult {
                        session_id: handle.session_id,
                        pid: handle.pid,
                        notices: handle.notices,
                    })
                }
                Err(failure) => {
                    report_conflicts(&inner, game_id, &failure.notices);
                    Err(failure.into())
                }
            }
        })
        .await
    }

    /// Kills a running game and what it started.
    pub async fn stop(&self, game_id: Uuid) -> Result<()> {
        self.run(|inner| async move { Ok(inner.launcher.stop(game_id).await?) })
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
