//! Friend tokens, the list of revoked ones and the relay messages
//! (`protocol/v1/lapis-identity.md` §12).

use serde::{Deserialize, Serialize};

use crate::document_kind::is_hex;
use crate::{DocMeta, DocumentFormatError, Hlc, KIND_FRIEND_TOKEN, SignedEnvelope, UserId};

/// The most ids in `revokedTokens`.
pub const MAX_REVOKED_TOKENS: usize = 500;
/// The kinds a relay request may ask for.
pub const RELAY_KINDS: [&str; 3] = ["profile", "stats", "presence"];
/// The `kind` of the unsigned last-seen hint.
pub const KIND_LAST_SEEN: &str = "lastSeen";

/// What a user gives a friend so a relay hands over their documents: signed by the issuer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendTokenPayload {
    pub issuer: UserId,
    pub holder: UserId,
    /// 128 random bits as 32 lower-case hex digits.
    pub token_id: String,
    pub issued_at_ms: i64,
}

impl FriendTokenPayload {
    pub fn check(&self) -> Result<(), DocumentFormatError> {
        let mut paths = Vec::new();
        if !is_hex(&self.token_id, 32) {
            paths.push("/tokenId".to_owned());
        }
        if self.issuer == self.holder {
            paths.push("/holder".to_owned());
        }
        if paths.is_empty() {
            Ok(())
        } else {
            Err(DocumentFormatError::Invalid { paths })
        }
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

/// The tokens a user no longer honours.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevokedTokensPayload {
    pub version: String,
    pub issued_at_ms: i64,
    pub ids: Vec<String>,
}

impl RevokedTokensPayload {
    pub fn meta(&self) -> DocMeta {
        DocMeta {
            version: self.version.clone(),
            issued_at_ms: self.issued_at_ms,
        }
    }

    pub fn check(&self) -> Result<(), DocumentFormatError> {
        let mut paths = Vec::new();
        if self.version.parse::<Hlc>().is_err() {
            paths.push("/version".to_owned());
        }
        if self.ids.len() > MAX_REVOKED_TOKENS {
            paths.push("/ids".to_owned());
        }
        let mut seen = std::collections::HashSet::new();
        for (i, id) in self.ids.iter().enumerate().take(MAX_REVOKED_TOKENS) {
            if !is_hex(id, 32) || !seen.insert(id.as_str()) {
                paths.push(format!("/ids/{i}"));
            }
        }
        if paths.is_empty() {
            Ok(())
        } else {
            Err(DocumentFormatError::Invalid { paths })
        }
    }

    /// Whether `token_id` is listed.
    pub fn revokes(&self, token_id: &str) -> bool {
        self.ids.iter().any(|id| id == token_id)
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

/// A request to a relay for the documents of `about`, signed by the asker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayRequestPayload {
    pub version: String,
    pub issued_at_ms: i64,
    pub about: UserId,
    /// The `friendToken` envelope `about` issued to the asker.
    pub token: SignedEnvelope,
    pub kinds: Vec<String>,
}

impl RelayRequestPayload {
    pub fn meta(&self) -> DocMeta {
        DocMeta {
            version: self.version.clone(),
            issued_at_ms: self.issued_at_ms,
        }
    }

    pub fn check(&self) -> Result<(), DocumentFormatError> {
        let mut paths = Vec::new();
        if self.version.parse::<Hlc>().is_err() {
            paths.push("/version".to_owned());
        }
        let known = self.kinds.iter().all(|k| RELAY_KINDS.contains(&k.as_str()));
        let mut unique = self.kinds.clone();
        unique.sort();
        unique.dedup();
        let sized = !self.kinds.is_empty() && self.kinds.len() <= RELAY_KINDS.len();
        if !(known && sized && unique.len() == self.kinds.len()) {
            paths.push("/kinds".to_owned());
        }
        if self.token.kind != KIND_FRIEND_TOKEN || self.token.check().is_err() {
            paths.push("/token".to_owned());
        }
        if paths.is_empty() {
            Ok(())
        } else {
            Err(DocumentFormatError::Invalid { paths })
        }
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

/// The unsigned hint a relay gives in place of a presence: when `about` was last seen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastSeenHint {
    pub kind: String,
    pub about: UserId,
    pub last_seen_ms: i64,
}

impl LastSeenHint {
    pub fn new(about: UserId, last_seen_ms: i64) -> Self {
        Self {
            kind: KIND_LAST_SEEN.to_owned(),
            about,
            last_seen_ms,
        }
    }

    pub fn check(&self) -> Result<(), DocumentFormatError> {
        let mut paths = Vec::new();
        if self.kind != KIND_LAST_SEEN {
            paths.push("/kind".to_owned());
        }
        if self.last_seen_ms < 0 {
            paths.push("/lastSeenMs".to_owned());
        }
        if paths.is_empty() {
            Ok(())
        } else {
            Err(DocumentFormatError::Invalid { paths })
        }
    }
}

#[cfg(test)]
#[path = "document_token_tests.rs"]
mod tests;
