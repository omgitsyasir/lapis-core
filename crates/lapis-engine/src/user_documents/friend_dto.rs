//! What `friend_documents` reports (`docs/reference/dtos.md`, "Other types"). Since
//! 0.1.0-beta.11.

use lapis_domain::{DeviceEntry, GameRef, PresenceState, StatsPayload, StoreIdRef};
use serde::{Deserialize, Serialize};

/// What a friend last published.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendDocuments {
    pub profile: Option<FriendProfile>,
    pub presence: Option<FriendPresence>,
    pub stats: Option<FriendStats>,
    /// When the newest of them arrived; absent when there is none.
    pub updated_at_ms: Option<i64>,
    /// Whether the newest of them came through a relay.
    pub via_relay: bool,
}

/// A friend's profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendProfile {
    pub version: String,
    pub issued_at_ms: i64,
    pub display_name: String,
    pub status_text: String,
    /// Only when the image is held: `avatar(hash)` then returns it.
    pub avatar_hash: Option<String>,
    pub accent: Option<String>,
    pub store_ids: Vec<StoreIdRef>,
    pub received_at_ms: i64,
}

/// A friend's presence as published. Whether they are online now is not decided here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendPresence {
    /// Absent when only a relay's last-seen hint is known.
    pub state: Option<PresenceState>,
    pub game: Option<GameRef>,
    pub last_seen_ms: i64,
    pub devices: Option<Vec<DeviceEntry>>,
    pub received_at_ms: i64,
}

/// A friend's playtime statistics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendStats {
    #[serde(flatten)]
    pub stats: StatsPayload,
    pub received_at_ms: i64,
}
