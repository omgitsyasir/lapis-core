//! What the engine tells a game unasked. `suspended` and `resumed` carry
//! [`EmptyParams`](crate::EmptyParams). The sync notices (IPC 1.2) are about the run's own game
//! and never carry a message, a URL or a path.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `achievementUnlocked`: the first unlock of an achievement, however it was reported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementUnlockedNotice {
    pub api_name: String,
    /// RFC 3339.
    pub unlocked_at: String,
    #[serde(flatten)]
    pub details: AchievementDetails,
}

/// What is stored about an unlocked achievement; each part is sent only when known.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementDetails {
    /// At most 256 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// At most 1024 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// `Common`, `Uncommon`, `Rare` or `UltraRare`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rarity: Option<String>,
    /// An absolute path to a local image, at most 4096 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_path: Option<String>,
}

/// `syncStateChanged` (since IPC 1.2): how the sync of one dataset of the run's game stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStateChangedNotice {
    /// One of [`SYNC_STATES`](crate::SYNC_STATES).
    pub state: String,
    /// One of [`SYNC_DATASETS`](crate::SYNC_DATASETS); sent when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dataset: Option<String>,
    /// The instance's display name, at most 128 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// With `state` `error` only: a stable code such as `remote.auth-required`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// `conflictDetected` (since IPC 1.2): the run's game has diverged saves to resolve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictDetectedNotice {
    /// Always `saves` today; one of [`SYNC_DATASETS`](crate::SYNC_DATASETS).
    pub dataset: String,
    /// At most 128 bytes.
    pub conflict_id: String,
}

/// `runAttributesChanged` (since IPC 1.3): the run's attributes changed; always the full map.
/// Sent to every connection of the run, the caller of `setRunAttribute` included, and only for
/// a real change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunAttributesChangedNotice {
    pub attributes: BTreeMap<String, String>,
}

/// `friendPresenceChanged` (since IPC 1.4): a friend came online, or started a different
/// game. Nothing is sent when one goes offline or stops playing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendPresenceChangedNotice {
    /// The friend's UserID, at most 64 bytes.
    pub user_id: String,
    /// The name to show, at most 64 bytes, with no control or bidirectional characters.
    pub display_name: String,
    pub online: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_game: Option<FriendGame>,
}

/// The game a friend plays, by name alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FriendGame {
    /// At most 64 bytes, with no control or bidirectional characters.
    pub name: String,
}

/// `friendRequestReceived` (since IPC 1.4): someone asked to be a friend. It names no UserID;
/// the request is answered in the host.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendRequestReceivedNotice {
    /// Sent when known: at most 64 bytes, with no control or bidirectional characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}
