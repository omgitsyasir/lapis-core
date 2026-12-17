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
    /// Since IPC 1.3.
    SetRunAttribute,
}

impl Method {
    pub const ALL: [Self; 11] = [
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
        Self::SetRunAttribute,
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
            Self::SetRunAttribute => "setRunAttribute",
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
    /// Since IPC 1.3.
    RunAttributesChanged,
    /// Since IPC 1.4.
    FriendPresenceChanged,
    /// Since IPC 1.4.
    FriendRequestReceived,
}

impl NotificationMethod {
    pub const ALL: [Self; 8] = [
        Self::AchievementUnlocked,
        Self::Suspended,
        Self::Resumed,
        Self::SyncStateChanged,
        Self::ConflictDetected,
        Self::RunAttributesChanged,
        Self::FriendPresenceChanged,
        Self::FriendRequestReceived,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AchievementUnlocked => "achievementUnlocked",
            Self::Suspended => "suspended",
            Self::Resumed => "resumed",
            Self::SyncStateChanged => "syncStateChanged",
            Self::ConflictDetected => "conflictDetected",
            Self::RunAttributesChanged => "runAttributesChanged",
            Self::FriendPresenceChanged => "friendPresenceChanged",
            Self::FriendRequestReceived => "friendRequestReceived",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|method| method.as_str() == name)
    }
}
