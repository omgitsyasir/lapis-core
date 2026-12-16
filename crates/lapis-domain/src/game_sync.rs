//! Where a game stands with sync: derived from the op log and the running passes, never
//! stored (`protocol/v1/lapis-sync.md` §5.1).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GameSyncKind {
    /// No instance carries the game's data.
    #[default]
    NotSynced,
    Synced,
    /// Changes here are not yet pushed.
    Pending,
    Syncing,
    /// Its save histories diverged.
    Conflict,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameSyncState {
    pub state: GameSyncKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<DateTime<Utc>>,
    /// Ops of the game waiting to be pushed.
    pub pending_ops: u32,
}
