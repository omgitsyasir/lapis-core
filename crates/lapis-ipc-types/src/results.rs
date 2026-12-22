//! What the engine answers each method with. `userIdentity`, `richPresence`, `suspendRequest`
//! and `statsUpdated` answer [`EmptyResult`]; `saveFlush` and `takeSnapshot` answer
//! [`ScheduledResult`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `{}`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmptyResult {}

/// `{"scheduled": true}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledResult {
    pub scheduled: bool,
}

impl Default for ScheduledResult {
    fn default() -> Self {
        Self { scheduled: true }
    }
}

/// `hello`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloResult {
    pub protocol_version: u32,
    /// The game's UUID.
    pub game_id: String,
    /// The game's own platform (its canonical id's namespace, lower-cased), when it is a valid
    /// `platform`. Since IPC 1.1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// The minor version of protocol 1 the engine speaks (3 since IPC 1.3). Absent means a
    /// minor of 2 or less. Since IPC 1.3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_minor: Option<u32>,
}

/// `achievementUnlocked`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementUnlockedResult {
    pub first_unlock: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlocked_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
}

/// `sessionInfo`: the run's open play session. Since IPC 1.1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfoResult {
    /// RFC 3339.
    pub started_at: String,
    /// Played in this session, time suspended not counted.
    pub playtime_seconds: u64,
    /// Every device's total, this session included.
    pub total_playtime_seconds: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_name: Option<String>,
    /// Absolute path to the game's cached icon image (a local file), when the engine has one.
    /// Optional; absent on older engines or when the game has no cached icon. Since
    /// `gpui-v0.1.5-gpui.1` / HUD 0.6.0-beta.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_icon_path: Option<String>,
    /// The run's attributes. An engine of minor 3 or more always sends it (`{}` when there are
    /// none); absent means an engine of minor 2 or less. Since IPC 1.3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<BTreeMap<String, String>>,
}

/// `setRunAttribute`: the run's attributes as they now are. Since IPC 1.3.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetRunAttributeResult {
    pub attributes: BTreeMap<String, String>,
}

/// `achievementSummary`. Since IPC 1.1.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementSummaryResult {
    pub unlocked: u32,
    pub total: u32,
    /// Newest first, at most 10.
    pub recent: Vec<RecentAchievement>,
    /// Not unlocked, with progress known; by `apiName`, at most 100.
    pub in_progress: Vec<InProgressAchievement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentAchievement {
    pub api_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// RFC 3339.
    pub unlocked_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rarity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InProgressAchievement {
    pub api_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub current: u32,
    pub max: u32,
}
