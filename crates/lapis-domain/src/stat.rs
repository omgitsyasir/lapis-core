//! A game's stats, as the game reports them over IPC (`statsUpdated`).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Number;
use uuid::Uuid;

/// The latest value of one named stat of a game on one platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStat {
    pub game_id: Uuid,
    /// Lower case, like `steam`.
    pub platform: String,
    /// The game's own name for it, 1 to 256 bytes.
    pub name: String,
    /// As the game sent it: an integer stays an integer.
    pub value: Number,
    pub updated_at: DateTime<Utc>,
}
