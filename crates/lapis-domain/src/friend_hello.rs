//! The signed messages two users exchange to become friends and to stop being friends
//! (`protocol/v1/lapis-identity.md` §16.3).

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{
    DeviceCertificate, DocumentFormatError, FUTURE_SKEW_MS, FriendTokenPayload,
    INVITE_SECRET_BYTES, KIND_DEVICE_CERTIFICATE, KIND_FRIEND_TOKEN, MAX_SIGNED_PAYLOAD_BYTES,
    SignedEnvelope, TransportId, UserId, base64url_decode,
};

/// The largest `hello` payload: what always fits a signed envelope.
pub const MAX_HELLO_PAYLOAD_BYTES: usize = MAX_SIGNED_PAYLOAD_BYTES;
/// How old a `hello` may be: the 7 days a transport queues it, plus the clock skew.
pub const HELLO_MAX_AGE_MS: i64 = 7 * 24 * 60 * 60 * 1000 + FUTURE_SKEW_MS;

/// The payload of a `hello`. Its `Debug` form hides the invite secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloPayload {
    pub issued_at_ms: i64,
    pub to: UserId,
    /// base64url of the sender's 32-byte Ed25519 public key.
    pub public_key: String,
    /// The `deviceCertificate` envelope of the sending device. The sender's `deviceList`
    /// follows as a message of its own.
    pub certificate: SignedEnvelope,
    /// The `friendToken` envelope the sender issued to `to`.
    pub token: SignedEnvelope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite_secret: Option<String>,
    pub wants_reply: bool,
}

impl fmt::Debug for HelloPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HelloPayload")
            .field("issued_at_ms", &self.issued_at_ms)
            .field("to", &self.to)
            .field("wants_reply", &self.wants_reply)
            .finish_non_exhaustive()
    }
}

fn check_hello_size(bytes: usize) -> Result<(), DocumentFormatError> {
    if bytes > MAX_HELLO_PAYLOAD_BYTES {
        return Err(DocumentFormatError::TooLarge { bytes });
    }
    Ok(())
}

impl HelloPayload {
    pub fn public_key_bytes(&self) -> Result<[u8; 32], DocumentFormatError> {
        base64url_decode(&self.public_key)
            .ok()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
            .ok_or_else(|| DocumentFormatError::at("/publicKey"))
    }

    /// Shape only; the time, the signer and the signatures are checked apart.
    pub fn check(&self) -> Result<(), DocumentFormatError> {
        let mut paths = Vec::new();
        if self.public_key_bytes().is_err() {
            paths.push("/publicKey".to_owned());
        }
        if self.sender_certificate().is_err() {
            paths.push("/certificate".to_owned());
        }
        if self.token.kind != KIND_FRIEND_TOKEN || self.token.check().is_err() {
            paths.push("/token".to_owned());
        }
        let secret_ok = self.invite_secret.as_deref().is_none_or(|secret| {
            base64url_decode(secret).is_ok_and(|b| b.len() == INVITE_SECRET_BYTES)
        });
        if !secret_ok {
            paths.push("/inviteSecret".to_owned());
        }
        if paths.is_empty() {
            Ok(())
        } else {
            Err(DocumentFormatError::Invalid { paths })
        }
    }

    /// The certificate of the sending device, as written. No signature is verified.
    pub fn sender_certificate(&self) -> Result<DeviceCertificate, DocumentFormatError> {
        let envelope = &self.certificate;
        Some(envelope)
            .filter(|e| e.kind == KIND_DEVICE_CERTIFICATE && e.check().is_ok())
            .and_then(|e| e.payload_bytes().ok())
            .and_then(|bytes| DeviceCertificate::from_payload(&bytes).ok())
            .ok_or_else(|| DocumentFormatError::at("/certificate"))
    }

    /// For a `hello` that came directly: the transport it came over is one of the sending
    /// device's.
    pub fn check_transport(&self, transport: &TransportId) -> Result<(), DocumentFormatError> {
        if !self.sender_certificate()?.transport_ids.contains(transport) {
            return Err(DocumentFormatError::at("/certificate"));
        }
        Ok(())
    }

    /// Refuses one dated over 10 minutes ahead of `now_ms`, or older than [`HELLO_MAX_AGE_MS`].
    pub fn check_time(&self, now_ms: i64) -> Result<(), DocumentFormatError> {
        let ahead = self.issued_at_ms > now_ms.saturating_add(FUTURE_SKEW_MS);
        let old = self.issued_at_ms < now_ms.saturating_sub(HELLO_MAX_AGE_MS);
        if ahead || old {
            return Err(DocumentFormatError::at("/issuedAtMs"));
        }
        Ok(())
    }

    /// The token's payload, refused unless `signer` (who signed the `hello`) owns `publicKey`
    /// and the certificate, and issued the token to `to`. No signature is verified.
    pub fn check_signer(&self, signer: &UserId) -> Result<FriendTokenPayload, DocumentFormatError> {
        if UserId::from_public_key(&self.public_key_bytes()?) != *signer {
            return Err(DocumentFormatError::at("/publicKey"));
        }
        if self.certificate.user_id != *signer || self.sender_certificate()?.user_id != *signer {
            return Err(DocumentFormatError::at("/certificate"));
        }
        self.token
            .payload_bytes()
            .ok()
            .and_then(|bytes| FriendTokenPayload::from_payload(&bytes).ok())
            .filter(|t| self.token.user_id == *signer && t.issuer == *signer && t.holder == self.to)
            .ok_or_else(|| DocumentFormatError::at("/token"))
    }

    pub fn to_payload(&self) -> Result<Vec<u8>, DocumentFormatError> {
        let bytes = serde_json::to_vec(self).map_err(|_| DocumentFormatError::whole())?;
        check_hello_size(bytes.len())?;
        Ok(bytes)
    }

    pub fn from_payload(bytes: &[u8]) -> Result<Self, DocumentFormatError> {
        check_hello_size(bytes.len())?;
        let payload: Self =
            serde_json::from_slice(bytes).map_err(|_| DocumentFormatError::whole())?;
        payload.check()?;
        Ok(payload)
    }
}

/// The payload of a `friendRemove`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendRemovePayload {
    pub issued_at_ms: i64,
    pub to: UserId,
}

impl FriendRemovePayload {
    /// Refuses one dated over 10 minutes ahead of `now_ms`.
    pub fn check(&self, now_ms: i64) -> Result<(), DocumentFormatError> {
        if self.issued_at_ms > now_ms.saturating_add(FUTURE_SKEW_MS) {
            return Err(DocumentFormatError::at("/issuedAtMs"));
        }
        Ok(())
    }

    pub fn to_payload(&self) -> Result<Vec<u8>, DocumentFormatError> {
        serde_json::to_vec(self).map_err(|_| DocumentFormatError::whole())
    }

    pub fn from_payload(bytes: &[u8]) -> Result<Self, DocumentFormatError> {
        check_hello_size(bytes.len())?;
        serde_json::from_slice(bytes).map_err(|_| DocumentFormatError::whole())
    }
}

#[cfg(test)]
#[path = "friend_hello_tests.rs"]
mod tests;
