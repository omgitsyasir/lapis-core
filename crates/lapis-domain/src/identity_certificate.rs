//! The documents of a user's devices: certificate, revocation and the user key record
//! (`protocol/v1/lapis-identity.md` §5).

use serde::{Deserialize, Serialize};

use crate::{IdentityFormatError, UserId, base64url_decode};

/// The most transport ids one certificate names.
pub const MAX_TRANSPORT_IDS: usize = 8;
/// The longest transport id, in bytes.
pub const MAX_TRANSPORT_ID_BYTES: usize = 128;
/// The longest device id in a certificate, in bytes.
pub const MAX_CERT_DEVICE_ID_BYTES: usize = 128;

/// The largest serialized certificate payload, JSON escapes included, that this core signs, so
/// that a `deviceList` of 32 devices fits an envelope. Readers do not check it.
pub const MAX_CERTIFICATE_PAYLOAD_BYTES: usize = 448;

/// How a device can be reached through one kind of transport.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TransportId {
    /// `^[a-z][a-z0-9.-]{0,31}$`.
    pub kind: String,
    /// 1 to 128 UTF-8 bytes.
    pub id: String,
}

fn bad_ids(reason: &str) -> IdentityFormatError {
    IdentityFormatError::BadTransportIds {
        reason: reason.to_owned(),
    }
}

/// `ids` without duplicates, sorted by (kind, id), or why they can't be used.
pub fn check_transport_ids(ids: &[TransportId]) -> Result<Vec<TransportId>, IdentityFormatError> {
    if ids.len() > MAX_TRANSPORT_IDS {
        return Err(bad_ids("more than 8 ids"));
    }
    for item in ids {
        let kind_ok = item.kind.len() <= 32
            && item.kind.starts_with(|c: char| c.is_ascii_lowercase())
            && item
                .kind
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
        if !kind_ok {
            return Err(bad_ids("a kind does not match ^[a-z][a-z0-9.-]{0,31}$"));
        }
        if item.id.is_empty() || item.id.len() > MAX_TRANSPORT_ID_BYTES {
            return Err(bad_ids("an id is not 1 to 128 bytes"));
        }
    }
    let mut out = ids.to_vec();
    out.sort();
    out.dedup();
    Ok(out)
}

/// Whether `serial` is 16 lower-case hex digits.
pub fn is_serial(serial: &str) -> bool {
    serial.len() == 16
        && serial
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The entity of a `deviceCertificate` op.
pub fn certificate_entity(user_id: &UserId, device_id: &str) -> String {
    format!("{user_id}/{device_id}")
}

/// The entity of a `deviceRevocation` op.
pub fn revocation_entity(user_id: &UserId, serial: &str) -> String {
    format!("{user_id}/{serial}")
}

/// The payload of a `deviceCertificate` envelope. It carries no device name or type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCertificate {
    pub user_id: UserId,
    pub device_id: String,
    pub transport_ids: Vec<TransportId>,
    pub issued_at_ms: i64,
    /// 16 lower-case hex digits from 64 random bits; a string so JS hosts never round it.
    pub serial: String,
}

impl DeviceCertificate {
    pub fn check(&self) -> Result<(), IdentityFormatError> {
        if self.device_id.is_empty() || self.device_id.len() > MAX_CERT_DEVICE_ID_BYTES {
            return Err(bad_ids("deviceId is not 1 to 128 bytes"));
        }
        if !is_serial(&self.serial) {
            return Err(bad_ids("serial is not 16 hex digits"));
        }
        check_transport_ids(&self.transport_ids).map(|_| ())
    }

    /// What a certificate about to be signed must also keep: a payload of at most
    /// [`MAX_CERTIFICATE_PAYLOAD_BYTES`]. Reading one does not check it.
    pub fn check_issue_size(&self) -> Result<(), IdentityFormatError> {
        if self.to_payload()?.len() > MAX_CERTIFICATE_PAYLOAD_BYTES {
            return Err(bad_ids("the certificate would be over 448 bytes"));
        }
        Ok(())
    }

    /// The JSON bytes that are signed.
    pub fn to_payload(&self) -> Result<Vec<u8>, IdentityFormatError> {
        serde_json::to_vec(self).map_err(|_| IdentityFormatError::BadEnvelope {
            reason: "certificate is not serializable".into(),
        })
    }

    /// Reads a signed payload.
    pub fn from_payload(bytes: &[u8]) -> Result<Self, IdentityFormatError> {
        let cert: Self =
            serde_json::from_slice(bytes).map_err(|_| IdentityFormatError::BadEnvelope {
                reason: "payload is not a device certificate".into(),
            })?;
        cert.check()?;
        Ok(cert)
    }
}

/// The payload of a `deviceRevocation` envelope: the certificate with this serial is void.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRevocation {
    pub user_id: UserId,
    pub device_id: String,
    pub serial: String,
    pub revoked_at_ms: i64,
}

impl DeviceRevocation {
    pub fn to_payload(&self) -> Result<Vec<u8>, IdentityFormatError> {
        serde_json::to_vec(self).map_err(|_| IdentityFormatError::BadEnvelope {
            reason: "revocation is not serializable".into(),
        })
    }

    pub fn from_payload(bytes: &[u8]) -> Result<Self, IdentityFormatError> {
        let value: Self =
            serde_json::from_slice(bytes).map_err(|_| IdentityFormatError::BadEnvelope {
                reason: "payload is not a device revocation".into(),
            })?;
        if !is_serial(&value.serial) || value.device_id.is_empty() {
            return Err(IdentityFormatError::BadEnvelope {
                reason: "revocation has a bad serial or deviceId".into(),
            });
        }
        Ok(value)
    }
}

/// The value of a `userKey` op: the public key behind a UserID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserKeyRecord {
    pub user_id: UserId,
    /// base64url of the 32-byte Ed25519 public key.
    pub public_key: String,
    pub created_at_ms: i64,
}

impl UserKeyRecord {
    /// The public key, when the record is well formed and the UserID is its hash.
    pub fn checked_public_key(&self) -> Result<[u8; 32], IdentityFormatError> {
        let key = base64url_decode(&self.public_key)
            .ok()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
            .ok_or(IdentityFormatError::BadUserId)?;
        if UserId::from_public_key(&key) != self.user_id {
            return Err(IdentityFormatError::BadUserId);
        }
        Ok(key)
    }
}

#[cfg(test)]
#[path = "identity_certificate_tests.rs"]
mod tests;
