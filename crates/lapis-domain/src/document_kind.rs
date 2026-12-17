//! The envelope kinds, limits and the common head of the signed documents
//! (`protocol/v1/lapis-identity.md` §9).

use serde::{Deserialize, Serialize};

use crate::{DocumentFormatError, Hlc};

/// The envelope kind of the public profile.
pub const KIND_PROFILE: &str = "profile";
/// The envelope kind of the merged presence of a user.
pub const KIND_PRESENCE: &str = "presence";
/// The envelope kind of the playtime statistics.
pub const KIND_STATS: &str = "stats";
/// The envelope kind of one chunk of an avatar.
pub const KIND_AVATAR_CHUNK: &str = "avatarChunk";
/// The envelope kind of a key rotation, signed by the old key.
pub const KIND_KEY_ROTATION: &str = "keyRotation";
/// The envelope kind of the new key's acceptance, nested inside a rotation.
pub const KIND_KEY_ROTATION_ACCEPT: &str = "keyRotationAccept";
/// The envelope kind of the list of revoked friend tokens.
pub const KIND_REVOKED_TOKENS: &str = "revokedTokens";
/// The envelope kind of a friend token.
pub const KIND_FRIEND_TOKEN: &str = "friendToken";
/// The envelope kind of a relay request.
pub const KIND_RELAY_REQUEST: &str = "relayRequest";
/// The envelope kind of the state one own device tells the others.
pub const KIND_OWN_PRESENCE: &str = "ownPresence";
/// The envelope kind of the identity settings.
pub const KIND_IDENTITY_SETTINGS: &str = "identitySettings";
/// The envelope kind of the synced record of a friend invite.
pub const KIND_INVITE: &str = "invite";
/// The envelope kind of the message that opens or answers a friendship.
pub const KIND_HELLO: &str = "hello";
/// The envelope kind of the message that ends a friendship.
pub const KIND_FRIEND_REMOVE: &str = "friendRemove";

/// The largest message handed to a transport, a `forward` wrapper included: 46 KiB.
pub const MAX_WIRE_BYTES: usize = 46 * 1024;
/// The largest payload of a document, so base64url and the envelope fields stay within 34 KiB.
pub const MAX_DOCUMENT_PAYLOAD_BYTES: usize = 25_000;
/// The largest avatar file.
pub const AVATAR_MAX_BYTES: usize = 256 * 1024;
/// The largest avatar width or height, in pixels.
pub const AVATAR_MAX_DIMENSION: u32 = 512;
/// The most raw bytes in one avatar chunk.
pub const CHUNK_BYTES: usize = 24 * 1024;
/// The most chunks of one avatar.
pub const MAX_CHUNKS: usize = 12;
/// How far ahead of the receiver's clock a document may be dated: 10 minutes.
pub const FUTURE_SKEW_MS: i64 = 600_000;
/// How long a receiver keeps an incomplete avatar: 10 minutes.
pub const ASSEMBLY_TTL_MS: i64 = 600_000;

/// The documents a user publishes to friends, and that a friend caches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocumentKind {
    Profile,
    Presence,
    Stats,
    KeyRotation,
    RevokedTokens,
}

impl DocumentKind {
    pub const ALL: [DocumentKind; 5] = [
        Self::Profile,
        Self::Presence,
        Self::Stats,
        Self::KeyRotation,
        Self::RevokedTokens,
    ];

    /// The envelope kind.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Profile => KIND_PROFILE,
            Self::Presence => KIND_PRESENCE,
            Self::Stats => KIND_STATS,
            Self::KeyRotation => KIND_KEY_ROTATION,
            Self::RevokedTokens => KIND_REVOKED_TOKENS,
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }

    /// Whether an envelope kind is one of the five documents. They count against the limit of
    /// ten documents a minute; `avatarChunk` and the rest count as messages only.
    pub fn is_document(kind: &str) -> bool {
        Self::parse(kind).is_some()
    }
}

/// Refuses a payload over [`MAX_DOCUMENT_PAYLOAD_BYTES`].
pub fn check_payload_size(bytes: usize) -> Result<(), DocumentFormatError> {
    if bytes > MAX_DOCUMENT_PAYLOAD_BYTES {
        return Err(DocumentFormatError::TooLarge { bytes });
    }
    Ok(())
}

/// The head every payload carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocMeta {
    /// The text of a [`Hlc`], from the engine's clock, so it only goes up across devices.
    pub version: String,
    pub issued_at_ms: i64,
}

impl DocMeta {
    /// The parsed version. A `/issuedAtMs` more than ten minutes ahead of `now_ms` is refused,
    /// and so is a version whose wall time is, else one hostile document would pin the cache.
    pub fn check(&self, now_ms: i64) -> Result<Hlc, DocumentFormatError> {
        let version: Hlc = self
            .version
            .parse()
            .map_err(|_| DocumentFormatError::at("/version"))?;
        let mut paths = Vec::new();
        if self.issued_at_ms > now_ms.saturating_add(FUTURE_SKEW_MS) {
            paths.push("/issuedAtMs".to_owned());
        }
        let limit = now_ms.saturating_add(FUTURE_SKEW_MS);
        if !i64::try_from(version.wall).is_ok_and(|wall| wall <= limit) {
            paths.push("/version".to_owned());
        }
        if paths.is_empty() {
            Ok(version)
        } else {
            Err(DocumentFormatError::Invalid { paths })
        }
    }
}

/// Whether `text` is `len` lower-case hex digits.
pub(crate) fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `text` holds a control character or a bidirectional control.
pub(crate) fn has_bad_char(text: &str) -> bool {
    text.chars().any(|c| {
        c.is_control()
            || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
                | '\u{200E}' | '\u{200F}' | '\u{061C}')
    })
}

#[cfg(test)]
#[path = "document_kind_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "document_fixtures_tests.rs"]
mod fixtures_tests;
