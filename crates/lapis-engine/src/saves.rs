//! Saves outside a launch.

use lapis_domain::SaveLineageEntry;
use uuid::Uuid;

use crate::{
    ConflictReason, EngineEvent, LapisEngine, LaunchRequestDto, RestoreResult, Result, SaveChange,
    SnapshotResult,
};

impl LapisEngine {
    /// Records the saves as they are now. `request` says which game and how it would be run,
    /// which decides where its saves are.
    pub async fn snapshot_saves(&self, request: LaunchRequestDto) -> Result<SnapshotResult> {
        self.run(|inner| async move {
            let game_id = request.game_id;
            let taken = inner.launcher.snapshot_saves(request.into()).await?;
            let result = SnapshotResult::from(taken);
            if let Some(save_id) = result.conflict_copy.clone() {
                let reason = ConflictReason::ConflictCopy;
                inner.publish(EngineEvent::conflict(game_id, reason, Some(save_id)));
            }
            if result.change == SaveChange::ChangedOutside {
                let reason = ConflictReason::ChangedOutside;
                let save_id = result.fingerprint.clone();
                inner.publish(EngineEvent::conflict(game_id, reason, save_id));
            }
            Ok(result)
        })
        .await
    }

    /// Puts an earlier save state back, keeping the one it replaces.
    pub async fn restore_saves(
        &self,
        request: LaunchRequestDto,
        save_id: &str,
    ) -> Result<RestoreResult> {
        let save_id = save_id.to_owned();
        self.run(|inner| async move {
            let game_id = request.game_id;
            let report = inner
                .launcher
                .restore_saves(request.into(), &save_id)
                .await?;
            let result = RestoreResult::from(report);
            if result.diverged {
                let reason = ConflictReason::Diverged;
                let save_id = result.preserved.clone();
                inner.publish(EngineEvent::conflict(game_id, reason, save_id));
            }
            Ok(result)
        })
        .await
    }

    /// The recorded save states of a game, newest first.
    pub async fn save_history(&self, game_id: Uuid, limit: u32) -> Result<Vec<SaveLineageEntry>> {
        self.blocking(move |inner| Ok(inner.store.save_history(game_id, limit)?))
            .await
    }
}

#[cfg(test)]
#[path = "saves_tests.rs"]
mod tests;
