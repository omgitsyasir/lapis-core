//! A key rotation: signed by the old key, and accepted by the new one in a nested envelope
//! (`protocol/v1/lapis-identity.md` §13). The signatures are the engine's to check; the shape
//! and the UserID of the new key are checked here.

use serde::{Deserialize, Serialize};

use crate::{
    DocMeta, DocumentFormatError, Hlc, KIND_KEY_ROTATION_ACCEPT, SignedEnvelope, UserId,
    base64url_decode,
};

/// What the new key signs in the nested envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RotationAccept {
    pub old_user_id: UserId,
    pub new_user_id: UserId,
    pub at_ms: i64,
}

/// The payload of a `keyRotation` envelope, signed by the old key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyRotationPayload {
    pub version: String,
    pub issued_at_ms: i64,
    pub old_user_id: UserId,
    pub new_user_id: UserId,
    /// base64url of the new 32-byte public key.
    pub new_public_key: String,
    pub at_ms: i64,
    /// A `keyRotationAccept` envelope signed by the new key.
    pub accept: SignedEnvelope,
}

impl KeyRotationPayload {
    pub fn meta(&self) -> DocMeta {
        DocMeta {
            version: self.version.clone(),
            issued_at_ms: self.issued_at_ms,
        }
    }

    /// The new public key, when it is 32 bytes and `newUserId` is its UserID.
    pub fn new_key(&self) -> Result<[u8; 32], DocumentFormatError> {
        let key = base64url_decode(&self.new_public_key)
            .ok()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
            .ok_or_else(|| DocumentFormatError::at("/newPublicKey"))?;
        if UserId::from_public_key(&key) != self.new_user_id {
            return Err(DocumentFormatError::at("/newUserId"));
        }
        Ok(key)
    }

    /// The accept record inside the nested envelope; its signature is not checked here.
    pub fn accepted(&self) -> Result<RotationAccept, DocumentFormatError> {
        let bad = || DocumentFormatError::at("/accept");
        let envelope = &self.accept;
        let shape = envelope.kind == KIND_KEY_ROTATION_ACCEPT
            && envelope.user_id == self.new_user_id
            && envelope.check().is_ok();
        if !shape {
            return Err(bad());
        }
        let bytes = envelope.payload_bytes().map_err(|_| bad())?;
        let record: RotationAccept = serde_json::from_slice(&bytes).map_err(|_| bad())?;
        let same = record.old_user_id == self.old_user_id
            && record.new_user_id == self.new_user_id
            && record.at_ms == self.at_ms;
        if same { Ok(record) } else { Err(bad()) }
    }

    /// Every member at fault, as JSON Pointers.
    pub fn check(&self) -> Result<(), DocumentFormatError> {
        let mut paths = Vec::new();
        if self.version.parse::<Hlc>().is_err() {
            paths.push("/version".to_owned());
        }
        if self.old_user_id == self.new_user_id {
            paths.push("/newUserId".to_owned());
        }
        if let Err(DocumentFormatError::Invalid { paths: more }) = self.new_key() {
            paths.extend(more);
        }
        if self.accepted().is_err() {
            paths.push("/accept".to_owned());
        }
        paths.dedup();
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

#[cfg(test)]
#[path = "document_rotation_tests.rs"]
mod tests;
