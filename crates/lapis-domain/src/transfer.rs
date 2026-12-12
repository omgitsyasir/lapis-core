use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    CanonicalId, CoreError, DeliveredContent, GameSourceKind, GameState, PendingCommit,
    TransferState, TreeHash,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TransferKind {
    /// Archives from a server, then install scripts.
    ServerDownload,
    /// A run of an external tool.
    ToolRun,
    /// A depot tool's acquisition.
    Depot,
    /// A multi-source peer swarm.
    Swarm,
    Packaging,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferStep {
    pub name: String,
    pub state: TransferState,
    pub progress: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferError {
    /// Stable and machine-readable (`tool.exit`, `disk.full`).
    pub code: String,
    pub message: String,
    pub retryable: bool,
    /// What the player can do about it.
    pub action: Option<String>,
}

/// A transfer of a game's files to this computer. Record first: the job is persisted before
/// its first byte moves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferJob {
    pub id: Uuid,
    pub kind: TransferKind,
    pub state: TransferState,
    pub canonical_id: Option<CanonicalId>,
    /// The game record it fills, once bound.
    pub game_id: Option<Uuid>,
    pub title: String,
    pub source_kind: GameSourceKind,
    pub driver_key: String,
    pub source_label: Option<String>,
    pub destination: Option<String>,
    pub steps: Vec<TransferStep>,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub bytes_per_second: Option<f64>,
    /// The newest lines of output, oldest first.
    pub log_tail: Vec<String>,
    pub error: Option<TransferError>,
    /// Driver-specific detail, opaque here.
    pub driver_state: Option<String>,
    /// The tree hash the files must have, when a source says.
    #[serde(default)]
    pub expected_tree_hash: Option<TreeHash>,
    /// What came with the files. Persisted because a resume can skip the provider.
    #[serde(default)]
    pub delivered: Option<DeliveredContent>,
    /// Set while the new files are being swapped in.
    #[serde(default)]
    pub pending_commit: Option<PendingCommit>,
    /// The transfer made the game record, so discarding the job may remove it.
    pub record_created: bool,
    /// The game's resting state when queued, restored if the transfer doesn't finish.
    pub previous_game_state: Option<GameState>,
    /// Times started; resume and retry add one.
    pub attempt: u32,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub ended_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}

impl TransferJob {
    pub fn new(
        kind: TransferKind,
        source_kind: GameSourceKind,
        title: impl Into<String>,
        now: DateTime<Utc>,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind,
            state: TransferState::Queued,
            canonical_id: None,
            game_id: None,
            title: title.into(),
            source_kind,
            driver_key: String::new(),
            source_label: None,
            destination: None,
            steps: Vec::new(),
            bytes_done: 0,
            bytes_total: None,
            bytes_per_second: None,
            log_tail: Vec::new(),
            error: None,
            driver_state: None,
            expected_tree_hash: None,
            delivered: None,
            pending_commit: None,
            record_created: false,
            previous_game_state: None,
            attempt: 0,
            created_at: now,
            started_at: None,
            ended_at: None,
            updated_at: now,
        }
    }

    pub fn transition_to(
        &mut self,
        to: TransferState,
        now: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        use TransferState::*;

        if to == self.state {
            return Ok(());
        }
        let from = self.state;
        self.state = from.transition(to)?;
        self.updated_at = now;
        match to {
            Running => {
                // Resuming from pause continues the same attempt.
                if self.started_at.is_none() {
                    self.started_at = Some(now);
                    self.attempt = self.attempt.saturating_add(1);
                }
                self.ended_at = None;
            }
            Queued => {
                // Resuming from pause, through the queue, is still the same attempt.
                if from != Paused {
                    self.started_at = None;
                }
                self.ended_at = None;
                self.error = None;
            }
            Completed | Failed | Cancelled | Interrupted => self.ended_at = Some(now),
            Paused => {}
        }
        Ok(())
    }

    /// Whether the files arrived: a resume then only runs the remaining steps.
    pub fn download_completed(&self) -> bool {
        self.steps
            .first()
            .is_some_and(|s| s.state == TransferState::Completed)
    }

    pub fn can_resume(&self) -> bool {
        match self.state {
            TransferState::Interrupted | TransferState::Cancelled => true,
            TransferState::Failed => self.error.as_ref().is_none_or(|e| e.retryable),
            _ => false,
        }
    }

    /// 0..=1 when the size is known.
    pub fn progress(&self) -> Option<f64> {
        let total = self.bytes_total.filter(|&t| t > 0)?;
        Some((self.bytes_done as f64 / total as f64).min(1.0))
    }

    pub fn estimated_seconds_remaining(&self) -> Option<f64> {
        let total = self.bytes_total?;
        let speed = self.bytes_per_second.filter(|&s| s > 0.0)?;
        (total > self.bytes_done).then(|| (total - self.bytes_done) as f64 / speed)
    }
}

#[cfg(test)]
#[path = "transfer_tests.rs"]
mod tests;
