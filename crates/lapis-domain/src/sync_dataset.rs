//! The datasets a sync instance can carry (`protocol/v1/lapis-sync.md` §3): which kinds of op
//! belong to which.

use serde::{Deserialize, Serialize};

use crate::OpKind;

/// A group of op kinds that an instance carries, or not, as one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Dataset {
    Library,
    Playtime,
    Achievements,
    History,
    ConfigProfiles,
    Saves,
    Identity,
    Friends,
    JoinMailbox,
}

impl Dataset {
    /// Every dataset, in the order the protocol lists them.
    pub const ALL: [Dataset; 9] = [
        Self::Library,
        Self::Playtime,
        Self::Achievements,
        Self::History,
        Self::ConfigProfiles,
        Self::Saves,
        Self::Identity,
        Self::Friends,
        Self::JoinMailbox,
    ];

    /// The datasets a user or a manifest may choose. `identity`, `friends` and `joinMailbox` are
    /// implicit: a remote carries them by the rules of `lapis-sync.md` §6.8, never by a list.
    pub const SELECTABLE: [Dataset; 6] = [
        Self::Library,
        Self::Playtime,
        Self::Achievements,
        Self::History,
        Self::ConfigProfiles,
        Self::Saves,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::Playtime => "playtime",
            Self::Achievements => "achievements",
            Self::History => "history",
            Self::ConfigProfiles => "configProfiles",
            Self::Saves => "saves",
            Self::Identity => "identity",
            Self::Friends => "friends",
            Self::JoinMailbox => "joinMailbox",
        }
    }

    /// Whether the dataset only goes to end-to-end encrypted remotes, or to a remote that was
    /// opted in (`lapis-sync.md` §6.8).
    pub fn is_private(self) -> bool {
        matches!(self, Self::Identity | Self::Friends)
    }

    /// Whether an instance can carry the dataset at all. `identity`, `friends` and
    /// `joinMailbox` are not registered: their ops are never pushed, exported, pulled or
    /// applied. Syncing them between a user's devices is deferred 0.6.0.
    pub fn is_synced(self) -> bool {
        !matches!(self, Self::Identity | Self::Friends | Self::JoinMailbox)
    }

    /// The inverse of [`as_str`](Self::as_str).
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.as_str() == text)
    }

    /// The op kinds of this dataset.
    pub fn kinds(self) -> &'static [OpKind] {
        match self {
            Self::Library => &[
                OpKind::Game,
                OpKind::Alias,
                OpKind::Device,
                OpKind::GameExtensionSettings,
                OpKind::ExtensionConfig,
                OpKind::HostSettings,
            ],
            Self::Playtime => &[OpKind::Playtime],
            Self::Achievements => &[OpKind::Achievement, OpKind::AchievementDefinitions],
            Self::History => &[OpKind::Session],
            Self::ConfigProfiles => &[OpKind::ConfigProfile],
            Self::Saves => &[OpKind::SaveNode, OpKind::SaveLabel, OpKind::SaveHead],
            Self::Identity => &[
                OpKind::UserKey,
                OpKind::DeviceCertificate,
                OpKind::DeviceRevocation,
                OpKind::Profile,
                OpKind::IdentitySettings,
                OpKind::KeyRotation,
            ],
            Self::Friends => &[
                OpKind::Friend,
                OpKind::FriendToken,
                OpKind::Invite,
                OpKind::RevokedTokens,
            ],
            Self::JoinMailbox => &[OpKind::JoinRequest, OpKind::JoinGrant],
        }
    }
}

impl OpKind {
    /// The dataset that carries ops of this kind.
    pub fn dataset(self) -> Dataset {
        match self {
            Self::Game
            | Self::Alias
            | Self::Device
            | Self::GameExtensionSettings
            | Self::ExtensionConfig
            | Self::HostSettings => Dataset::Library,
            Self::Playtime => Dataset::Playtime,
            Self::Achievement | Self::AchievementDefinitions => Dataset::Achievements,
            Self::Session => Dataset::History,
            Self::ConfigProfile => Dataset::ConfigProfiles,
            Self::SaveNode | Self::SaveLabel | Self::SaveHead => Dataset::Saves,
            Self::UserKey
            | Self::DeviceCertificate
            | Self::DeviceRevocation
            | Self::Profile
            | Self::IdentitySettings
            | Self::KeyRotation => Dataset::Identity,
            Self::Friend | Self::FriendToken | Self::Invite | Self::RevokedTokens => {
                Dataset::Friends
            }
            Self::JoinRequest | Self::JoinGrant => Dataset::JoinMailbox,
        }
    }
}

#[cfg(test)]
#[path = "sync_dataset_tests.rs"]
mod tests;
