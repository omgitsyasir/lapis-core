use serde::{Deserialize, Serialize};

use crate::CoreError;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TransferState {
    #[default]
    Queued,
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
    /// The engine stopped while it was active; resume or discard, never silently lost.
    Interrupted,
}

impl TransferState {
    pub const ALL: [Self; 7] = [
        Self::Queued,
        Self::Running,
        Self::Paused,
        Self::Completed,
        Self::Failed,
        Self::Cancelled,
        Self::Interrupted,
    ];

    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Paused)
    }

    /// Staying put is always fine. `Completed` is final.
    pub fn can_become(self, to: Self) -> bool {
        use TransferState::*;

        let allowed: &[Self] = match self {
            Queued => &[Running, Paused, Failed, Cancelled, Interrupted],
            Running => &[Queued, Paused, Completed, Failed, Cancelled, Interrupted],
            Paused => &[Queued, Running, Failed, Cancelled, Interrupted],
            Completed => &[],
            Failed => &[Queued, Cancelled],
            Cancelled => &[Queued],
            Interrupted => &[Queued, Cancelled],
        };

        self == to || allowed.contains(&to)
    }

    pub fn transition(self, to: Self) -> Result<Self, CoreError> {
        if self.can_become(to) {
            Ok(to)
        } else {
            Err(CoreError::InvalidTransferTransition { from: self, to })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TransferState::{self, *};

    #[test]
    fn completed_is_final_and_a_stopped_job_requeues() {
        for to in TransferState::ALL {
            assert_eq!(Completed.can_become(to), to == Completed);
        }
        for stopped in [Failed, Cancelled, Interrupted] {
            assert_eq!(stopped.transition(Queued), Ok(Queued));
            assert!(stopped.transition(Running).is_err());
        }
    }
}
