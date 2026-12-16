//! The method names. A wire name is always the variant's name with its first letter lower-cased
//! (`SuspendRequest` is `suspendRequest`).

use serde::{Deserialize, Serialize};

/// What a game (or its companion) may ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Method {
    Hello,
    UserIdentity,
    AchievementUnlocked,
    RichPresence,
    SaveFlush,
    SuspendRequest,
    /// Since IPC 1.1.
    StatsUpdated,
    /// Since IPC 1.1.
    SessionInfo,
    /// Since IPC 1.1.
    AchievementSummary,
    /// Since IPC 1.1.
    TakeSnapshot,
}

impl Method {
    pub const ALL: [Self; 10] = [
        Self::Hello,
        Self::UserIdentity,
        Self::AchievementUnlocked,
        Self::RichPresence,
        Self::SaveFlush,
        Self::SuspendRequest,
        Self::StatsUpdated,
        Self::SessionInfo,
        Self::AchievementSummary,
        Self::TakeSnapshot,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hello => "hello",
            Self::UserIdentity => "userIdentity",
            Self::AchievementUnlocked => "achievementUnlocked",
            Self::RichPresence => "richPresence",
            Self::SaveFlush => "saveFlush",
            Self::SuspendRequest => "suspendRequest",
            Self::StatsUpdated => "statsUpdated",
            Self::SessionInfo => "sessionInfo",
            Self::AchievementSummary => "achievementSummary",
            Self::TakeSnapshot => "takeSnapshot",
        }
    }

    /// The method of a wire name, matched exactly.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|method| method.as_str() == name)
    }
}

/// What the engine tells a game without being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotificationMethod {
    AchievementUnlocked,
    Suspended,
    Resumed,
    /// Since IPC 1.2.
    SyncStateChanged,
    /// Since IPC 1.2.
    ConflictDetected,
}

impl NotificationMethod {
    pub const ALL: [Self; 5] = [
        Self::AchievementUnlocked,
        Self::Suspended,
        Self::Resumed,
        Self::SyncStateChanged,
        Self::ConflictDetected,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AchievementUnlocked => "achievementUnlocked",
            Self::Suspended => "suspended",
            Self::Resumed => "resumed",
            Self::SyncStateChanged => "syncStateChanged",
            Self::ConflictDetected => "conflictDetected",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|method| method.as_str() == name)
    }
}
