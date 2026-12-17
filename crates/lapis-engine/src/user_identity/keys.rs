//! The user key: an Ed25519 key that lives only in the keychain, never in `records.db`
//! (`protocol/v1/lapis-identity.md` §3, §4).

use std::fmt;

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use lapis_domain::{
    DeviceCertificate, DeviceRevocation, KIND_DEVICE_CERTIFICATE, KIND_DEVICE_REVOCATION,
    SignedEnvelope, TransportId, UserId, UserKeyRecord, base64url_decode, base64url_encode,
    signing_bytes,
};
use lapis_extensions::SecretStore;
use zeroize::Zeroizing;

use super::codes::IdentityError;
use super::random::random_bytes;

/// The keychain service of everything the identity keeps there.
pub(crate) const SERVICE: &str = "lapis-identity";
/// The account of the user key: base64url of the 32-byte secret.
pub(crate) const USER_KEY_ACCOUNT: &str = "user-key";

/// The account of the key a rotation is about to make the user key (Since 0.1.0-beta.11).
pub(crate) const USER_KEY_NEXT_ACCOUNT: &str = "user-key-next";

/// The user's signing key. Zeroized when dropped; `Debug` shows only the UserID.
pub(crate) struct UserKey(SigningKey);

impl fmt::Debug for UserKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("UserKey").field(&self.user_id()).finish()
    }
}

impl UserKey {
    pub(crate) fn from_secret(secret: &[u8; 32]) -> Self {
        Self(SigningKey::from_bytes(secret))
    }

    pub(crate) fn generate() -> Result<Self, IdentityError> {
        let secret = Zeroizing::new(random_bytes::<32>()?);
        Ok(Self::from_secret(&secret))
    }

    pub(crate) fn secret(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.0.to_bytes())
    }

    pub(crate) fn public(&self) -> [u8; 32] {
        self.0.verifying_key().to_bytes()
    }

    pub(crate) fn user_id(&self) -> UserId {
        UserId::from_public_key(&self.public())
    }

    /// The `userKey` record that announces this key.
    pub(crate) fn record(&self, created_at_ms: i64) -> UserKeyRecord {
        UserKeyRecord {
            user_id: self.user_id(),
            public_key: base64url_encode(&self.public()),
            created_at_ms,
        }
    }

    pub(crate) fn sign_envelope(
        &self,
        kind: &str,
        payload: &[u8],
    ) -> Result<SignedEnvelope, IdentityError> {
        let signature = self.0.sign(&signing_bytes(kind, payload));
        let envelope = SignedEnvelope::new(kind, self.user_id(), payload, &signature.to_bytes());
        envelope.check_size()?;
        Ok(envelope)
    }

    /// A certificate for `device_id`, signed.
    pub(crate) fn certify(
        &self,
        device_id: &str,
        transport_ids: Vec<TransportId>,
        serial: &str,
        issued_at_ms: i64,
    ) -> Result<SignedEnvelope, IdentityError> {
        let certificate = DeviceCertificate {
            user_id: self.user_id(),
            device_id: device_id.to_owned(),
            transport_ids,
            issued_at_ms,
            serial: serial.to_owned(),
        };
        certificate.check()?;
        self.sign_envelope(KIND_DEVICE_CERTIFICATE, &certificate.to_payload()?)
    }

    /// A revocation of the certificate `serial` of `device_id`, signed.
    pub(crate) fn revoke(
        &self,
        device_id: &str,
        serial: &str,
        revoked_at_ms: i64,
    ) -> Result<SignedEnvelope, IdentityError> {
        let revocation = DeviceRevocation {
            user_id: self.user_id(),
            device_id: device_id.to_owned(),
            serial: serial.to_owned(),
            revoked_at_ms,
        };
        self.sign_envelope(KIND_DEVICE_REVOCATION, &revocation.to_payload()?)
    }
}

/// A fresh certificate serial: 16 lower-case hex digits from 64 random bits.
pub(crate) fn new_serial() -> Result<String, IdentityError> {
    let bytes = random_bytes::<8>()?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Checks the size, that the UserID belongs to `public_key`, and the signature (strictly).
/// Returns the payload bytes. Every failure is `BadSignature`.
pub(crate) fn verify_envelope(
    envelope: &SignedEnvelope,
    public_key: &[u8; 32],
) -> Result<Vec<u8>, IdentityError> {
    let bad = |_| IdentityError::BadSignature;
    envelope.check().map_err(bad)?;
    if envelope.user_id != UserId::from_public_key(public_key) {
        return Err(IdentityError::BadSignature);
    }
    let key = VerifyingKey::from_bytes(public_key).map_err(|_| IdentityError::BadSignature)?;
    let signature = Signature::from_bytes(&envelope.signature().map_err(bad)?);
    let message = envelope.bytes_to_verify().map_err(bad)?;
    key.verify_strict(&message, &signature)
        .map_err(|_| IdentityError::BadSignature)?;
    envelope.payload_bytes().map_err(bad)
}

fn read_account(
    secrets: &dyn SecretStore,
    account: &str,
) -> Result<Option<UserKey>, IdentityError> {
    let Some(text) = secrets.get(SERVICE, account)? else {
        return Ok(None);
    };
    let text = Zeroizing::new(text);
    let secret = base64url_decode(&text)
        .ok()
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
        .map(Zeroizing::new);
    Ok(secret.map(|secret| UserKey::from_secret(&secret)))
}

fn write_account(
    secrets: &dyn SecretStore,
    account: &str,
    key: &UserKey,
) -> Result<(), IdentityError> {
    let text = Zeroizing::new(base64url_encode(&*key.secret()));
    Ok(secrets.set(SERVICE, account, &text)?)
}

/// The key in the keychain. A missing or damaged entry is `None`.
pub(crate) fn load_user_key(secrets: &dyn SecretStore) -> Result<Option<UserKey>, IdentityError> {
    read_account(secrets, USER_KEY_ACCOUNT)
}

pub(crate) fn store_user_key(
    secrets: &dyn SecretStore,
    key: &UserKey,
) -> Result<(), IdentityError> {
    write_account(secrets, USER_KEY_ACCOUNT, key)
}

pub(crate) fn delete_user_key(secrets: &dyn SecretStore) -> Result<(), IdentityError> {
    Ok(secrets.delete(SERVICE, USER_KEY_ACCOUNT)?)
}

/// The key a rotation made and has not yet promoted. A missing or damaged entry is `None`.
pub(crate) fn load_next_key(secrets: &dyn SecretStore) -> Result<Option<UserKey>, IdentityError> {
    read_account(secrets, USER_KEY_NEXT_ACCOUNT)
}

pub(crate) fn store_next_key(
    secrets: &dyn SecretStore,
    key: &UserKey,
) -> Result<(), IdentityError> {
    write_account(secrets, USER_KEY_NEXT_ACCOUNT, key)
}

pub(crate) fn delete_next_key(secrets: &dyn SecretStore) -> Result<(), IdentityError> {
    Ok(secrets.delete(SERVICE, USER_KEY_NEXT_ACCOUNT)?)
}

fn join_account(request_id: &str) -> String {
    format!("join/{request_id}")
}

/// The one-time X25519 secret of a join request, kept until the join ends.
pub(crate) fn store_join_secret(
    secrets: &dyn SecretStore,
    request_id: &str,
    secret: &[u8; 32],
) -> Result<(), IdentityError> {
    let text = Zeroizing::new(base64url_encode(secret));
    Ok(secrets.set(SERVICE, &join_account(request_id), &text)?)
}

/// The one-time secret of `request_id`. A missing or damaged entry is `None`.
pub(crate) fn load_join_secret(
    secrets: &dyn SecretStore,
    request_id: &str,
) -> Result<Option<Zeroizing<[u8; 32]>>, IdentityError> {
    let Some(text) = secrets.get(SERVICE, &join_account(request_id))? else {
        return Ok(None);
    };
    let text = Zeroizing::new(text);
    Ok(base64url_decode(&text)
        .ok()
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
        .map(Zeroizing::new))
}

pub(crate) fn delete_join_secret(
    secrets: &dyn SecretStore,
    request_id: &str,
) -> Result<(), IdentityError> {
    Ok(secrets.delete(SERVICE, &join_account(request_id))?)
}
