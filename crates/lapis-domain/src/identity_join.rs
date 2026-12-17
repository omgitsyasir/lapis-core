//! The records of the join mailbox and the join code (`protocol/v1/lapis-identity.md` §7).

use serde::{Deserialize, Serialize};

use crate::{Base32Case, IdentityFormatError, SignedEnvelope, base32_encode, base64url_decode};

/// How long a join request lives.
pub const JOIN_TTL_MS: i64 = 15 * 60 * 1000;
/// The most open join requests one device has.
pub const MAX_OPEN_PER_DEVICE: usize = 3;
/// The most open join requests in all.
pub const MAX_OPEN_TOTAL: usize = 10;
/// The longest device name, in bytes.
pub const MAX_JOIN_NAME_BYTES: usize = 128;
/// The longest OS label, in bytes.
pub const MAX_JOIN_OS_BYTES: usize = 32;

const CODE_DOMAIN: &[u8] = b"lapis-join-v1\0";

fn bad(reason: &str) -> IdentityFormatError {
    IdentityFormatError::BadJoinRecord {
        reason: reason.to_owned(),
    }
}

/// The value of a `joinRequest` op. It never has a code field: the code is shown by the joiner
/// only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinRequestRecord {
    /// A lower-case UUID; also the op's entity.
    pub request_id: String,
    pub device_id: String,
    /// base64url of the one-time X25519 public key.
    pub join_key: String,
    pub name: String,
    pub os: String,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

/// The value of a `joinGrant` op.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinGrantRecord {
    pub request_id: String,
    /// base64url of the sealed user key.
    pub sealed: String,
    pub certificate: SignedEnvelope,
    pub device_list: SignedEnvelope,
}

/// `text` trimmed, when it is 1 to `max` bytes without control characters.
pub fn clean_label(text: &str, max: usize) -> Result<String, IdentityFormatError> {
    let text = text.trim();
    if text.is_empty() || text.len() > max || text.chars().any(char::is_control) {
        return Err(bad("a label is empty, too long or has control characters"));
    }
    Ok(text.to_owned())
}

/// Whether `id` is a lower-case UUID text.
pub fn is_request_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

impl JoinRequestRecord {
    pub fn check(&self) -> Result<(), IdentityFormatError> {
        if !is_request_id(&self.request_id) {
            return Err(bad("requestId is not a lower-case UUID"));
        }
        if self.device_id.is_empty() || self.device_id.len() > 128 {
            return Err(bad("deviceId is not 1 to 128 bytes"));
        }
        self.join_key_bytes()?;
        for (label, max) in [
            (&self.name, MAX_JOIN_NAME_BYTES),
            (&self.os, MAX_JOIN_OS_BYTES),
        ] {
            if clean_label(label, max)? != *label {
                return Err(bad("a label is not trimmed"));
            }
        }
        if self.expires_at_ms <= self.created_at_ms {
            return Err(bad("the request expires before it is made"));
        }
        Ok(())
    }

    /// The one-time public key.
    pub fn join_key_bytes(&self) -> Result<[u8; 32], IdentityFormatError> {
        base64url_decode(&self.join_key)
            .ok()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
            .ok_or_else(|| bad("joinKey is not 32 bytes of base64url"))
    }
}

/// The code the joiner shows: the first 50 bits of
/// `blake3("lapis-join-v1\0" || requestId || joinKey)` as `XXXXX-XXXXX`.
pub fn join_code(request_id: &str, join_key: &[u8; 32]) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(CODE_DOMAIN);
    hasher.update(request_id.as_bytes());
    hasher.update(join_key);
    let digest = hasher.finalize();
    let text = base32_encode(&digest.as_bytes()[..7], Base32Case::Upper);
    format!("{}-{}", &text[..5], &text[5..10])
}

fn normalize(code: &str) -> Vec<u8> {
    code.bytes()
        .filter(|b| *b != b' ' && *b != b'-')
        .map(|b| b.to_ascii_uppercase())
        .collect()
}

/// Whether `typed` is `expected`, ignoring case, spaces and `-`. The whole strings are always
/// compared.
pub fn codes_match(typed: &str, expected: &str) -> bool {
    let (typed, expected) = (normalize(typed), normalize(expected));
    let mut diff = typed.len() ^ expected.len();
    for i in 0..typed.len().max(expected.len()) {
        let a = typed.get(i).copied().unwrap_or(0);
        let b = expected.get(i).copied().unwrap_or(0);
        diff |= usize::from(a ^ b);
    }
    diff == 0
}

#[cfg(test)]
#[path = "identity_join_tests.rs"]
mod tests;
