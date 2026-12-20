//! The fields of a friend record, each synced on its own by a `friend` op
//! (`protocol/v1/lapis-identity.md` §16.1).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::document_kind::is_hex;
use crate::{
    DocumentFormatError, KIND_DEVICE_CERTIFICATE, KIND_DEVICE_LIST, KIND_FRIEND_TOKEN,
    SignedEnvelope, TransportId, UserId, base64url_decode, check_transport_ids,
};

/// Where a friendship stands. `Blocked` is never a value of the `state` field: a record is
/// blocked by its own `blocked` field ([`effective_friend_state`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FriendState {
    Outgoing,
    Incoming,
    Friend,
    Blocked,
}

impl FriendState {
    pub const ALL: [FriendState; 4] = [Self::Outgoing, Self::Incoming, Self::Friend, Self::Blocked];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Outgoing => "outgoing",
            Self::Incoming => "incoming",
            Self::Friend => "friend",
            Self::Blocked => "blocked",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == text)
    }
}

/// Where a record with `fields` stands: blocked while `blocked` is set, else what `state`
/// says. `None` when there is neither, and so no record.
pub fn effective_friend_state(fields: &BTreeMap<FriendField, Value>) -> Option<FriendState> {
    if fields.get(&FriendField::Blocked) == Some(&Value::Bool(true)) {
        return Some(FriendState::Blocked);
    }
    let state = fields.get(&FriendField::State).and_then(Value::as_str)?;
    FriendState::parse(state)
}

/// One synced field of a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FriendField {
    State,
    Nickname,
    AddedAtMs,
    DeviceList,
    Certificate,
    TokenForThem,
    TokenFromThem,
    PublicKey,
    PairTransport,
    /// Set (`true`) by a block, cleared only by an unblock.
    Blocked,
    /// Until when the removal of their transport peer is put off.
    DeferredUntilMs,
    /// The transports whose removal is put off, so that a block can still name them.
    DeferredTransports,
    /// When the newest `hello` accepted from them was issued; older ones are replays.
    HelloAtMs,
    /// When their rotation to another UserID was accepted: `hello`s of this one are dropped.
    RotatedAtMs,
}

/// The most transports a record keeps while their removal is put off.
pub const MAX_DEFERRED_TRANSPORTS: usize = 256;

/// The value of `tokenForThem`: the id of the token we issued to them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenRef {
    pub token_id: String,
}

impl FriendField {
    pub const ALL: [FriendField; 14] = [
        Self::State,
        Self::Nickname,
        Self::AddedAtMs,
        Self::DeviceList,
        Self::Certificate,
        Self::TokenForThem,
        Self::TokenFromThem,
        Self::PublicKey,
        Self::PairTransport,
        Self::Blocked,
        Self::DeferredUntilMs,
        Self::DeferredTransports,
        Self::HelloAtMs,
        Self::RotatedAtMs,
    ];

    /// Whether removing the record leaves this field.
    pub fn kept_by_removal(self) -> bool {
        matches!(
            self,
            Self::Blocked
                | Self::DeferredUntilMs
                | Self::DeferredTransports
                | Self::HelloAtMs
                | Self::RotatedAtMs
        )
    }

    /// Whether `entity` names a user and a field this build does not know: its ops wait for
    /// a build that does.
    pub fn names_unknown_field(entity: &str) -> bool {
        entity.split_once('/').is_some_and(|(user, field)| {
            UserId::parse(user).is_ok() && !field.is_empty() && Self::parse(field).is_none()
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::State => "state",
            Self::Nickname => "nickname",
            Self::AddedAtMs => "addedAtMs",
            Self::DeviceList => "deviceList",
            Self::Certificate => "certificate",
            Self::TokenForThem => "tokenForThem",
            Self::TokenFromThem => "tokenFromThem",
            Self::PublicKey => "publicKey",
            Self::PairTransport => "pairTransport",
            Self::Blocked => "blocked",
            Self::DeferredUntilMs => "deferredUntilMs",
            Self::DeferredTransports => "deferredTransports",
            Self::HelloAtMs => "helloAtMs",
            Self::RotatedAtMs => "rotatedAtMs",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.as_str() == text)
    }

    /// The entity of this field's ops: `<userId>/<field>`.
    pub fn entity(self, user: &UserId) -> String {
        format!("{user}/{}", self.as_str())
    }

    /// The inverse of [`entity`](Self::entity).
    pub fn parse_entity(entity: &str) -> Option<(UserId, Self)> {
        let (user, field) = entity.split_once('/')?;
        Some((UserId::parse(user).ok()?, Self::parse(field)?))
    }

    /// [`check_value`](Self::check_value) for the record of `user`: a `publicKey` must also
    /// hash to that UserID.
    pub fn check_for(self, user: &UserId, value: &Value) -> Result<(), DocumentFormatError> {
        self.check_value(value)?;
        let foreign = self == Self::PublicKey
            && public_key(value).is_some_and(|key| UserId::from_public_key(&key) != *user);
        if foreign {
            return Err(DocumentFormatError::at("/publicKey"));
        }
        Ok(())
    }

    /// Whether `value` has the field's shape. No signature is verified.
    pub fn check_value(self, value: &Value) -> Result<(), DocumentFormatError> {
        let envelope = |kind: &str| {
            serde_json::from_value::<SignedEnvelope>(value.clone()).is_ok_and(|e| e.kind == kind)
        };
        let ok = match self {
            Self::State => value
                .as_str()
                .and_then(FriendState::parse)
                .is_some_and(|state| state != FriendState::Blocked),
            Self::Blocked => value.as_bool() == Some(true),
            Self::Nickname => value.is_string(),
            Self::AddedAtMs | Self::DeferredUntilMs | Self::HelloAtMs | Self::RotatedAtMs => {
                value.as_i64().is_some_and(|ms| ms >= 0)
            }
            Self::DeferredTransports => serde_json::from_value::<Vec<TransportId>>(value.clone())
                .is_ok_and(|ids| {
                    let one = |id: &TransportId| check_transport_ids(std::slice::from_ref(id));
                    ids.len() <= MAX_DEFERRED_TRANSPORTS && ids.iter().all(|id| one(id).is_ok())
                }),
            Self::DeviceList => envelope(KIND_DEVICE_LIST),
            Self::Certificate => envelope(KIND_DEVICE_CERTIFICATE),
            Self::PublicKey => public_key(value).is_some(),
            Self::PairTransport => serde_json::from_value::<TransportId>(value.clone())
                .is_ok_and(|t| check_transport_ids(&[t]).is_ok()),
            Self::TokenForThem => serde_json::from_value::<TokenRef>(value.clone())
                .is_ok_and(|t| is_hex(&t.token_id, 32)),
            Self::TokenFromThem => envelope(KIND_FRIEND_TOKEN),
        };
        if ok {
            Ok(())
        } else {
            Err(DocumentFormatError::at(&format!("/{}", self.as_str())))
        }
    }
}

/// The 32 bytes of a `publicKey` value.
fn public_key(value: &Value) -> Option<[u8; 32]> {
    let bytes = base64url_decode(value.as_str()?).ok()?;
    <[u8; 32]>::try_from(bytes).ok()
}

#[cfg(test)]
#[path = "friend_record_tests.rs"]
mod tests;
