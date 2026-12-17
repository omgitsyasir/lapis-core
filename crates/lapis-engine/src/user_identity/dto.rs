//! What the identity calls report (`docs/reference/dtos.md`).

use std::fmt;

use chrono::{DateTime, Utc};
use lapis_domain::{UserId, base64url_decode, base64url_encode};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::DeviceDto;

/// Whether this device has a user identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum IdentityState {
    /// No identity here, or another device revoked this one's part of it.
    None,
    Ready {
        user_id: UserId,
        /// The first four characters of the UserID, upper case.
        fingerprint: String,
        created_at: DateTime<Utc>,
        device_id: String,
        /// The devices that hold a live certificate, this one first.
        devices: Vec<DeviceDto>,
    },
}

impl IdentityState {
    pub(crate) fn kind(&self) -> IdentityStateKind {
        match self {
            Self::None => IdentityStateKind::None,
            Self::Ready { .. } => IdentityStateKind::Ready,
        }
    }
}

/// The state without its detail, as `identityChanged` carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IdentityStateKind {
    None,
    Ready,
}

/// A recovery kit: its bytes and the text a person can keep. Both need the passphrase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryKitDto {
    /// 115 bytes; JSON carries them as a base64url string.
    #[serde(serialize_with = "to_base64url", deserialize_with = "from_base64url")]
    pub bytes: Vec<u8>,
    /// Base32 in groups of four with a checksum.
    pub text: String,
}

/// What `begin_join` returns: the request, and the code the user reads off this device's screen
/// and types into the approving one. This is the only place a code ever appears.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinRequestDto {
    pub request_id: String,
    pub device_id: String,
    /// base64url of the one-time X25519 public key.
    pub join_key: String,
    /// `XXXXX-XXXXX`.
    pub code: String,
    pub name: String,
    pub os: String,
    /// Unix epoch milliseconds.
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

// By hand: a log line must not carry the code.
impl fmt::Debug for JoinRequestDto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JoinRequestDto")
            .field("request_id", &self.request_id)
            .field("device_id", &self.device_id)
            .finish_non_exhaustive()
    }
}

/// An open join request as the approving device lists it. It has no code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinRequestInfo {
    pub request_id: String,
    pub device_id: String,
    pub name: String,
    pub os: String,
    /// Unix epoch milliseconds.
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

fn to_base64url<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&base64url_encode(bytes))
}

fn from_base64url<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    let text = String::deserialize(deserializer)?;
    base64url_decode(&text).map_err(serde::de::Error::custom)
}
