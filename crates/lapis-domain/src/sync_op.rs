//! One change of a synced value (`protocol/v1/lapis-sync.md` §2.1).

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::{GAME_RECORD_FIELDS, Hlc};

/// The op schema this build writes.
pub const OP_SCHEMA: u32 = 1;
/// The largest serialized op.
pub const MAX_OP_BYTES: usize = 262_144;
/// The longest `entity`.
pub const MAX_ENTITY_BYTES: usize = 512;
/// The most ops in a batch.
pub const MAX_BATCH_OPS: usize = 2000;
/// The most bytes in a batch.
pub const MAX_BATCH_BYTES: usize = 4_194_304;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpError {
    #[error("the op is {bytes} bytes; the limit is {MAX_OP_BYTES}")]
    TooLarge { bytes: usize },

    #[error("invalid op: {reason}")]
    Invalid { reason: String },
}

/// The entity kinds of §3. A [`SyncOp`] keeps its kind as text so unknown ones round-trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    Game,
    Alias,
    Playtime,
    AchievementDefinitions,
    Achievement,
    Session,
    ConfigProfile,
    SaveNode,
    SaveLabel,
    SaveHead,
    Device,
    GameExtensionSettings,
    ExtensionConfig,
    HostSettings,
    UserKey,
    DeviceCertificate,
    DeviceRevocation,
    JoinRequest,
    JoinGrant,
    Profile,
    IdentitySettings,
    KeyRotation,
    Friend,
    FriendToken,
    Invite,
    RevokedTokens,
}

impl OpKind {
    /// Every kind this build knows.
    pub const ALL: [OpKind; 26] = [
        Self::Game,
        Self::Alias,
        Self::Playtime,
        Self::AchievementDefinitions,
        Self::Achievement,
        Self::Session,
        Self::ConfigProfile,
        Self::SaveNode,
        Self::SaveLabel,
        Self::SaveHead,
        Self::Device,
        Self::GameExtensionSettings,
        Self::ExtensionConfig,
        Self::HostSettings,
        Self::UserKey,
        Self::DeviceCertificate,
        Self::DeviceRevocation,
        Self::JoinRequest,
        Self::JoinGrant,
        Self::Profile,
        Self::IdentitySettings,
        Self::KeyRotation,
        Self::Friend,
        Self::FriendToken,
        Self::Invite,
        Self::RevokedTokens,
    ];

    /// The kinds whose ops carry a signature the engine verifies. They are never tombstoned:
    /// a tombstone would hide signed state.
    pub const SIGNED_KINDS: [OpKind; 9] = [
        Self::UserKey,
        Self::DeviceCertificate,
        Self::DeviceRevocation,
        Self::Profile,
        Self::IdentitySettings,
        Self::KeyRotation,
        Self::FriendToken,
        Self::Invite,
        Self::RevokedTokens,
    ];

    /// Whether ops of this kind are signed ([`SIGNED_KINDS`](Self::SIGNED_KINDS)).
    pub fn is_signed(self) -> bool {
        Self::SIGNED_KINDS.contains(&self)
    }

    /// The inverse of [`as_str`](Self::as_str); `None` for a kind this build doesn't know.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Game => "game",
            Self::Alias => "alias",
            Self::Playtime => "playtime",
            Self::AchievementDefinitions => "achievementDefinitions",
            Self::Achievement => "achievement",
            Self::Session => "session",
            Self::ConfigProfile => "configProfile",
            Self::SaveNode => "saveNode",
            Self::SaveLabel => "saveLabel",
            Self::SaveHead => "saveHead",
            Self::Device => "device",
            Self::GameExtensionSettings => "gameExtensionSettings",
            Self::ExtensionConfig => "extensionConfig",
            Self::HostSettings => "hostSettings",
            Self::UserKey => "userKey",
            Self::DeviceCertificate => "deviceCertificate",
            Self::DeviceRevocation => "deviceRevocation",
            Self::JoinRequest => "joinRequest",
            Self::JoinGrant => "joinGrant",
            Self::Profile => "profile",
            Self::IdentitySettings => "identitySettings",
            Self::KeyRotation => "keyRotation",
            Self::Friend => "friend",
            Self::FriendToken => "friendToken",
            Self::Invite => "invite",
            Self::RevokedTokens => "revokedTokens",
        }
    }
}

/// What an op does to its target.
#[derive(Debug, Clone, PartialEq)]
pub enum OpChange {
    Set(Value),
    Tombstone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOp {
    pub op_id: String,
    pub schema: u32,
    pub hlc: Hlc,
    pub device_id: String,
    pub kind: String,
    pub entity: String,
    /// A JSON pointer into the entity; `""` is the entity itself.
    pub field: String,
    #[serde(
        default,
        deserialize_with = "some_value",
        skip_serializing_if = "Option::is_none"
    )]
    pub value: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tombstone: Option<bool>,
    /// Fields of a newer schema, kept as received.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// So that `"value": null` is a value, not an absent one.
fn some_value<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

impl SyncOp {
    /// An op written here, with its id built from the device and clock.
    pub fn local(
        device_id: &str,
        hlc: Hlc,
        kind: OpKind,
        entity: &str,
        field: &str,
        change: OpChange,
    ) -> Self {
        let (value, tombstone) = match change {
            OpChange::Set(value) => (Some(value), None),
            OpChange::Tombstone => (None, Some(true)),
        };
        Self {
            op_id: format!("{device_id}/{hlc}"),
            schema: OP_SCHEMA,
            hlc,
            device_id: device_id.to_owned(),
            kind: kind.as_str().to_owned(),
            entity: entity.to_owned(),
            field: field.to_owned(),
            value,
            tombstone,
            extra: Map::new(),
        }
    }

    /// The total order of §2.2: the greater wins.
    pub fn order(&self) -> (Hlc, &str) {
        (self.hlc, &self.device_id)
    }

    /// Whether the op is well formed and within the size limits.
    pub fn check(&self) -> Result<(), OpError> {
        let invalid = |reason: &str| OpError::Invalid {
            reason: reason.to_owned(),
        };
        if self.device_id.is_empty() {
            return Err(invalid("deviceId is empty"));
        }
        if self.op_id != format!("{}/{}", self.device_id, self.hlc) {
            return Err(invalid("opId is not deviceId/hlc"));
        }
        if self.entity.is_empty() || self.entity.len() > MAX_ENTITY_BYTES {
            return Err(invalid("entity is empty or longer than 512 bytes"));
        }
        if !self.field.is_empty() && !self.field.starts_with('/') {
            return Err(invalid("field is not a JSON pointer"));
        }
        if self.value.is_some() == (self.tombstone == Some(true)) {
            return Err(invalid("exactly one of value and tombstone is needed"));
        }
        if self.tombstone == Some(false) {
            return Err(invalid("tombstone must be true when present"));
        }
        let bytes = serde_json::to_vec(self)
            .map_err(|e| OpError::Invalid {
                reason: e.to_string(),
            })?
            .len();
        if bytes > MAX_OP_BYTES {
            return Err(OpError::TooLarge { bytes });
        }
        Ok(())
    }
}

/// Whether `field` is one an op of `kind` may name: a game's record fields and `/user/<key>`,
/// an achievement's `/devices/<device>`, a settings map's `/<key>`; any other kind only the
/// entity itself.
pub fn op_field_allowed(kind: OpKind, field: &str) -> bool {
    let one_segment = |rest: &str| !rest.is_empty() && !rest.contains('/');
    match kind {
        OpKind::Game => {
            field.is_empty()
                || field.strip_prefix("/user/").is_some_and(one_segment)
                || field
                    .strip_prefix('/')
                    .is_some_and(|key| GAME_RECORD_FIELDS.contains(&key))
        }
        OpKind::Achievement => field.strip_prefix("/devices/").is_some_and(one_segment),
        OpKind::GameExtensionSettings | OpKind::ExtensionConfig | OpKind::HostSettings => {
            field.strip_prefix('/').is_some_and(one_segment)
        }
        _ => field.is_empty(),
    }
}

/// The entity of a `playtime` op.
pub fn playtime_entity(game: &str, device: &str) -> String {
    format!("{game}/{device}")
}

/// The entity of an `achievement` op.
pub fn achievement_entity(game: &str, api_name: &str) -> String {
    format!("{game}/{api_name}")
}

/// The field of an `achievement` op: one device's progress.
pub fn achievement_field(device: &str) -> String {
    format!("/devices/{device}")
}

#[cfg(test)]
#[path = "sync_op_tests.rs"]
mod tests;
