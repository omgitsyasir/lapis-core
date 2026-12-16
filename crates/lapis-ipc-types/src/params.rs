//! What a game sends with each method. `sessionInfo` and `achievementSummary` take
//! [`EmptyParams`] (or none at all).

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Number;

/// `hello`: the run's token. Its `Debug` does not show the token.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloParams {
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<u64>,
}

impl fmt::Debug for HelloParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HelloParams")
            .field("token", &"..")
            .field("protocol_version", &self.protocol_version)
            .finish()
    }
}

/// `userIdentity`: who the player is on the platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserIdentityParams {
    pub platform: String,
    pub user_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// The game's id on the platform, 1 to 64 of `A-Za-z0-9-_.`. Since IPC 1.1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
}

/// `achievementUnlocked`: an unlock, or progress towards one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementUnlockedParams {
    pub platform: String,
    pub api_name: String,
    /// RFC 3339; the engine checks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlocked_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
}

/// `richPresence`: what the player is doing now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichPresenceParams {
    pub platform: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(
        default,
        deserialize_with = "null_as_default",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub fields: BTreeMap<String, String>,
}

/// `saveFlush` and `suspendRequest`: the platform alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformParams {
    pub platform: String,
}

/// `statsUpdated`: the latest value of each named stat. Since IPC 1.1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatsUpdatedParams {
    pub platform: String,
    pub stats: BTreeMap<String, Number>,
}

/// `takeSnapshot`: an optional label for the save it records. Since IPC 1.1.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeSnapshotParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// `setRunAttribute`: sets one attribute of the run, or removes it with `null`. Since IPC 1.3.
///
/// An absent `value` reads as `null`; it is always written, as `null` when removing. The
/// content rules (key pattern, value length, count) are the engine's, answered as
/// `run.invalidAttribute`; [`is_attribute_key`](crate::is_attribute_key) lets a client check first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetRunAttributeParams {
    pub key: String,
    #[serde(default)]
    pub value: Option<String>,
}

/// No params: `{}`, or none at all. Also the params of `suspended` and `resumed`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmptyParams {}

/// A `null` reads as the default, like an absent member.
fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Option::unwrap_or_default)
}
