use serde::{Deserialize, Serialize};

use crate::CoreError;

/// Where a game is in its life on this computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GameState {
    /// Known, but not offered by any source here.
    #[default]
    Catalog,
    /// Some source can deliver it.
    Available,
    /// A transfer is waiting to start.
    Queued,
    /// Files are being transferred.
    Transferring,
    /// Files are present but it needs setup first.
    Staged,
    Installed,
    Running,
    /// Running, with its processes frozen until it is resumed.
    Suspended,
    /// Its folder is gone, its files don't match their hash, or setup failed.
    Broken,
}

impl GameState {
    pub const ALL: [Self; 9] = [
        Self::Catalog,
        Self::Available,
        Self::Queued,
        Self::Transferring,
        Self::Staged,
        Self::Installed,
        Self::Running,
        Self::Suspended,
        Self::Broken,
    ];

    /// Whether the game's files are on this computer.
    pub fn has_files(self) -> bool {
        matches!(self, Self::Staged | Self::Installed) || self.is_running()
    }

    /// Whether the game has been started and not yet exited, frozen or not.
    pub fn is_running(self) -> bool {
        matches!(self, Self::Running | Self::Suspended)
    }

    pub fn is_transferring(self) -> bool {
        matches!(self, Self::Queued | Self::Transferring)
    }

    /// Whether this state may move to `to`. Staying put is always fine.
    pub fn can_become(self, to: Self) -> bool {
        use GameState::*;

        let allowed: &[Self] = match self {
            Catalog => &[Available, Queued, Staged, Installed],
            Available => &[Catalog, Queued, Staged, Installed],
            Queued => &[Transferring, Staged, Installed, Available, Catalog, Broken],
            Transferring => &[Queued, Staged, Installed, Available, Catalog, Broken],
            Staged => &[Installed, Broken, Queued, Available, Catalog],
            Installed => &[Running, Staged, Broken, Queued, Available, Catalog],
            Running => &[Installed, Broken, Suspended],
            Suspended => &[Running, Installed, Broken],
            Broken => &[Staged, Installed, Queued, Available, Catalog],
        };

        self == to || allowed.contains(&to)
    }

    pub fn transition(self, to: Self) -> Result<Self, CoreError> {
        if self.can_become(to) {
            Ok(to)
        } else {
            Err(CoreError::InvalidStateTransition { from: self, to })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::GameState::{self, *};

    #[test]
    fn a_transfer_cannot_queue_a_running_game() {
        assert!(Running.transition(Queued).is_err());
        assert!(Queued.transition(Running).is_err());
        assert_eq!(Installed.transition(Running), Ok(Running));
    }

    #[test]
    fn staying_put_is_allowed_and_only_installed_starts_running() {
        for from in GameState::ALL {
            assert!(from.can_become(from));
            assert_eq!(
                from.can_become(Running),
                matches!(from, Installed | Running | Suspended)
            );
        }
    }

    #[test]
    fn only_a_running_game_can_be_suspended() {
        for state in GameState::ALL {
            assert_eq!(
                state.can_become(Suspended),
                matches!(state, Running | Suspended)
            );
            assert_eq!(
                Suspended.can_become(state),
                matches!(state, Running | Suspended | Installed | Broken)
            );
            assert_eq!(state.is_running(), matches!(state, Running | Suspended));
        }
        assert!(Suspended.has_files());
    }

    #[test]
    fn a_queued_game_can_return_to_installed_or_staged() {
        assert_eq!(Queued.transition(Installed), Ok(Installed));
        assert_eq!(Queued.transition(Staged), Ok(Staged));
    }

    #[test]
    fn round_trips_by_name() {
        for state in GameState::ALL {
            let json = serde_json::to_string(&state).unwrap();
            assert_eq!(json, format!("\"{state:?}\""));
            assert_eq!(serde_json::from_str::<GameState>(&json).unwrap(), state);
        }
    }
}
