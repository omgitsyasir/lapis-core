//! Friend invites: the text a host hands over and the synced record of it
//! (`protocol/v1/lapis-identity.md` §16.2).

use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::document_kind::is_hex;
use crate::{DocumentFormatError, Hlc, UserId, base64url_decode, base64url_encode};

/// The shortest life of an invite.
pub const MIN_INVITE_TTL_SECONDS: u64 = 60;
/// The longest life of an invite: 7 days.
pub const MAX_INVITE_TTL_SECONDS: u64 = 604_800;
/// The bytes of an invite's one-time secret.
pub const INVITE_SECRET_BYTES: usize = 32;
/// The longest pairing string of a transport.
pub const MAX_PAIRING_BYTES: usize = 2048;
/// The longest invite text.
pub const MAX_INVITE_TEXT_BYTES: usize = 4096;
/// What the text form starts with; the base64url payload follows.
pub const INVITE_TEXT_PREFIX: &str = "lapis://friend?v=1&i=";

/// Refuses a time to live outside 60 seconds to 7 days.
pub fn check_invite_ttl(ttl_seconds: u64) -> Result<(), DocumentFormatError> {
    if (MIN_INVITE_TTL_SECONDS..=MAX_INVITE_TTL_SECONDS).contains(&ttl_seconds) {
        Ok(())
    } else {
        Err(DocumentFormatError::at("/ttlSeconds"))
    }
}

/// The SHA-256, in hex, of the secret's bytes; `secret` is their base64url.
pub fn invite_secret_hash(secret: &str) -> Result<String, DocumentFormatError> {
    let bytes = base64url_decode(secret)
        .ok()
        .filter(|bytes| bytes.len() == INVITE_SECRET_BYTES)
        .ok_or_else(|| DocumentFormatError::at("/secret"))?;
    Ok(Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// What an invite holds. Its `Debug` form hides the secret and the pairing string.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvitePayload {
    pub v: u32,
    pub user_id: UserId,
    /// base64url of 32 random bytes.
    pub secret: String,
    pub expires_at_ms: i64,
    /// Opaque: what the transport needs to pair.
    pub pairing: String,
}

impl fmt::Debug for InvitePayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InvitePayload")
            .field("v", &self.v)
            .field("user_id", &self.user_id)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish_non_exhaustive()
    }
}

impl InvitePayload {
    pub fn check(&self) -> Result<(), DocumentFormatError> {
        let mut paths = Vec::new();
        if self.v != 1 {
            paths.push("/v".to_owned());
        }
        if invite_secret_hash(&self.secret).is_err() {
            paths.push("/secret".to_owned());
        }
        if self.pairing.is_empty() || self.pairing.len() > MAX_PAIRING_BYTES {
            paths.push("/pairing".to_owned());
        }
        if paths.is_empty() {
            Ok(())
        } else {
            Err(DocumentFormatError::Invalid { paths })
        }
    }

    /// The raw payload: the JSON text.
    pub fn to_json(&self) -> Result<String, DocumentFormatError> {
        self.check()?;
        serde_json::to_string(self).map_err(|_| DocumentFormatError::whole())
    }

    /// The `lapis://friend` text, refused over [`MAX_INVITE_TEXT_BYTES`].
    pub fn to_text(&self) -> Result<String, DocumentFormatError> {
        let json = self.to_json()?;
        let text = format!("{INVITE_TEXT_PREFIX}{}", base64url_encode(json.as_bytes()));
        if text.len() > MAX_INVITE_TEXT_BYTES {
            return Err(DocumentFormatError::TooLarge { bytes: text.len() });
        }
        Ok(text)
    }

    /// Reads the text form or the raw JSON, either at most [`MAX_INVITE_TEXT_BYTES`]; white
    /// space around it is ignored.
    pub fn parse(input: &str) -> Result<Self, DocumentFormatError> {
        let input = input.trim();
        if input.len() > MAX_INVITE_TEXT_BYTES {
            return Err(DocumentFormatError::TooLarge { bytes: input.len() });
        }
        let json = match input.strip_prefix(INVITE_TEXT_PREFIX) {
            Some(encoded) => base64url_decode(encoded).map_err(|_| DocumentFormatError::whole())?,
            None => input.as_bytes().to_vec(),
        };
        let payload: Self =
            serde_json::from_slice(&json).map_err(|_| DocumentFormatError::whole())?;
        payload.check()?;
        Ok(payload)
    }
}

/// Where an invite stands. `Used` and `Cancelled` are terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InviteState {
    Open,
    Used,
    Cancelled,
}

/// The payload of a signed `invite` op. The secret itself is never stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteRecordPayload {
    /// The text of a [`Hlc`].
    pub version: String,
    /// 128 bits as 32 lower-case hex digits.
    pub invite_id: String,
    /// SHA-256 of the secret, as 64 hex digits.
    pub secret_hash: String,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    pub state: InviteState,
}

impl InviteRecordPayload {
    pub fn check(&self) -> Result<(), DocumentFormatError> {
        let mut paths = Vec::new();
        if self.version.parse::<Hlc>().is_err() {
            paths.push("/version".to_owned());
        }
        if !is_hex(&self.invite_id, 32) {
            paths.push("/inviteId".to_owned());
        }
        if !is_hex(&self.secret_hash, 64) {
            paths.push("/secretHash".to_owned());
        }
        if self.expires_at_ms <= self.created_at_ms {
            paths.push("/expiresAtMs".to_owned());
        }
        if paths.is_empty() {
            Ok(())
        } else {
            Err(DocumentFormatError::Invalid { paths })
        }
    }

    /// Whether it can still be accepted at `now_ms`.
    pub fn is_open(&self, now_ms: i64) -> bool {
        self.state == InviteState::Open && now_ms < self.expires_at_ms
    }

    /// Whether `secret` (base64url) is this invite's.
    pub fn matches_secret(&self, secret: &str) -> bool {
        invite_secret_hash(secret).is_ok_and(|hash| hash == self.secret_hash)
    }

    pub fn to_payload(&self) -> Result<Vec<u8>, DocumentFormatError> {
        serde_json::to_vec(self).map_err(|_| DocumentFormatError::whole())
    }

    pub fn from_payload(bytes: &[u8]) -> Result<Self, DocumentFormatError> {
        let payload: Self =
            serde_json::from_slice(bytes).map_err(|_| DocumentFormatError::whole())?;
        payload.check()?;
        Ok(payload)
    }
}

/// The version of one invite that counts among its verified ones: a terminal one beats any open
/// one whatever their versions; otherwise the greatest version.
pub fn effective_invite<'a>(
    versions: impl IntoIterator<Item = &'a InviteRecordPayload>,
) -> Option<&'a InviteRecordPayload> {
    versions.into_iter().max_by_key(|record| {
        (
            record.state != InviteState::Open,
            record.version.parse::<Hlc>().ok(),
        )
    })
}

#[cfg(test)]
#[path = "friend_invite_tests.rs"]
mod tests;
