//! The signed envelope that carries an identity document (`protocol/v1/lapis-identity.md` §4).
//! The domain never signs: it builds the bytes to sign and parses.

use serde::{Deserialize, Serialize};

use crate::{IdentityFormatError, UserId, base64url_decode, base64url_encode};

/// The largest serialized envelope.
pub const MAX_ENVELOPE_BYTES: usize = 34 * 1024;
/// The bytes of a serialized envelope with an empty payload and a kind of 32 characters.
pub const ENVELOPE_OVERHEAD_BYTES: usize = 215;
/// The largest payload that fits an envelope whatever its kind: base64url takes 4 bytes for 3.
pub const MAX_SIGNED_PAYLOAD_BYTES: usize = (MAX_ENVELOPE_BYTES - ENVELOPE_OVERHEAD_BYTES) / 4 * 3;
/// What every signature covers first, so a signature can't be moved to another purpose.
pub const SIGNING_PREFIX: &[u8] = b"lapis-doc-v1\0";
/// The envelope kind of a device certificate.
pub const KIND_DEVICE_CERTIFICATE: &str = "deviceCertificate";
/// The envelope kind of a device revocation.
pub const KIND_DEVICE_REVOCATION: &str = "deviceRevocation";
/// The envelope kind of a device list.
pub const KIND_DEVICE_LIST: &str = "deviceList";

/// A document and the user's signature over it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedEnvelope {
    pub kind: String,
    pub user_id: UserId,
    /// base64url of the exact JSON bytes that were signed.
    pub payload: String,
    /// base64url of the 64-byte Ed25519 signature.
    pub sig: String,
}

/// The bytes a signature covers: the prefix, `kind`, a NUL and the payload bytes.
pub fn signing_bytes(kind: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(SIGNING_PREFIX.len() + kind.len() + 1 + payload.len());
    out.extend_from_slice(SIGNING_PREFIX);
    out.extend_from_slice(kind.as_bytes());
    out.push(0);
    out.extend_from_slice(payload);
    out
}

impl SignedEnvelope {
    /// An envelope around `payload` and a signature made over [`signing_bytes`].
    pub fn new(kind: &str, user_id: UserId, payload: &[u8], signature: &[u8; 64]) -> Self {
        Self {
            kind: kind.to_owned(),
            user_id,
            payload: base64url_encode(payload),
            sig: base64url_encode(signature),
        }
    }

    /// The payload bytes.
    pub fn payload_bytes(&self) -> Result<Vec<u8>, IdentityFormatError> {
        base64url_decode(&self.payload).map_err(|_| bad("payload is not base64url"))
    }

    /// The signature bytes.
    pub fn signature(&self) -> Result<[u8; 64], IdentityFormatError> {
        base64url_decode(&self.sig)
            .ok()
            .and_then(|bytes| <[u8; 64]>::try_from(bytes).ok())
            .ok_or_else(|| bad("sig is not 64 bytes of base64url"))
    }

    /// The bytes this envelope's signature must cover.
    pub fn bytes_to_verify(&self) -> Result<Vec<u8>, IdentityFormatError> {
        Ok(signing_bytes(&self.kind, &self.payload_bytes()?))
    }

    /// The serialized size, refused over [`MAX_ENVELOPE_BYTES`].
    pub fn check_size(&self) -> Result<usize, IdentityFormatError> {
        let bytes = serde_json::to_vec(self)
            .map_err(|_| bad("not serializable"))?
            .len();
        if bytes > MAX_ENVELOPE_BYTES {
            return Err(IdentityFormatError::TooLarge { bytes });
        }
        Ok(bytes)
    }

    /// Shape and size: a kind of letters and digits, a base64url payload, a 64-byte signature.
    pub fn check(&self) -> Result<(), IdentityFormatError> {
        let kind_ok = self.kind.len() <= 32
            && self.kind.starts_with(|c: char| c.is_ascii_alphabetic())
            && self.kind.chars().all(|c| c.is_ascii_alphanumeric());
        if !kind_ok {
            return Err(bad("kind is not 1 to 32 letters and digits"));
        }
        self.payload_bytes()?;
        self.signature()?;
        self.check_size().map(|_| ())
    }
}

fn bad(reason: &str) -> IdentityFormatError {
    IdentityFormatError::BadEnvelope {
        reason: reason.to_owned(),
    }
}

#[cfg(test)]
#[path = "identity_envelope_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "identity_size_tests.rs"]
mod identity_size_tests;
