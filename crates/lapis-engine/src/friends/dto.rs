//! What the friend calls answer.

use std::fmt;

use lapis_domain::{FriendState, GameRef, TransportId, UserId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::codes::FriendError;
use super::contact;
use super::records::{FriendRecord, certificates};
use crate::engine::Inner;
use crate::user_documents::cached_profile;

/// The `state` of `friendChanged`: a record's, or `none` once the record is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FriendChange {
    Outgoing,
    Incoming,
    Friend,
    Blocked,
    None,
}

impl From<FriendState> for FriendChange {
    fn from(state: FriendState) -> Self {
        match state {
            FriendState::Outgoing => Self::Outgoing,
            FriendState::Incoming => Self::Incoming,
            FriendState::Friend => Self::Friend,
            FriendState::Blocked => Self::Blocked,
        }
    }
}

/// A friend, a request either way, or a blocked user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendDto {
    pub user_id: UserId,
    pub fingerprint: String,
    pub state: FriendState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Only when the image is held.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_hash: Option<String>,
    pub online: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_seen_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_game: Option<GameRef>,
    pub added_at_ms: i64,
    pub devices: Vec<FriendDeviceDto>,
}

/// The certified device of a friend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendDeviceDto {
    pub device_id: String,
    pub transport_ids: Vec<TransportId>,
    /// Whether this device has reached one of the transports since start.
    pub direct: bool,
}

/// An invite just made. Its `Debug` form hides the payload and the text, which hold the
/// secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteDto {
    pub invite_id: String,
    /// The JSON payload.
    pub payload: String,
    /// The `lapis://friend` form of the payload.
    pub text: String,
    pub expires_at_ms: i64,
}

impl fmt::Debug for InviteDto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InviteDto")
            .field("invite_id", &self.invite_id)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish_non_exhaustive()
    }
}

/// An invite that can still be accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenInviteDto {
    pub invite_id: String,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

pub(super) fn describe(inner: &Inner, record: FriendRecord) -> Result<FriendDto, FriendError> {
    let user = &record.user_id;
    let devices = certificates(&inner.store, &record)?
        .into_iter()
        .map(|c| FriendDeviceDto {
            direct: inner.friends.contacts.direct(&c.transport_ids),
            device_id: c.device_id,
            transport_ids: c.transport_ids,
        })
        .collect();
    let profile = cached_profile(inner, user)?;
    let presence = inner.store.document(user, "presence")?;
    let last_seen_ms = presence.and_then(|row| row.doc.get("lastSeenMs").and_then(Value::as_i64));
    let seen = contact::seen(inner, &record)?;
    Ok(FriendDto {
        fingerprint: user.fingerprint(),
        state: record.state,
        nickname: record.nickname,
        display_name: profile.as_ref().map(|p| p.display_name.clone()),
        avatar_hash: profile.and_then(|p| p.avatar_hash),
        online: seen.online,
        last_seen_ms,
        in_game: seen.in_game,
        added_at_ms: record.added_at_ms,
        devices,
        user_id: record.user_id,
    })
}
