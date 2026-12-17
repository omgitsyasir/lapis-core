//! Sealing the user key to a joining device's one-time key (`protocol/v1/lapis-identity.md`
//! §7.3): X25519, then XChaCha20-Poly1305 with the request id as associated data.
//!
//! `sealed` = ephemeral public key (32) || nonce (24) || ciphertext of the 32-byte secret and
//! its tag (48), 104 bytes. The AEAD key is derived from the DH output, the ephemeral public
//! key and the join key, so the raw DH output is never used as a key.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use x25519_dalek::{PublicKey, SharedSecret, StaticSecret};
use zeroize::Zeroizing;

use super::codes::IdentityError;
use super::random::random_bytes;

/// The length of a sealed key, in bytes.
pub(crate) const SEALED_LEN: usize = 32 + 24 + 32 + 16;

const KEY_CONTEXT: &str = "lapis-join-v1 seal";

/// A one-time key pair: the secret (kept in the keychain) and the public key (in the request).
pub(crate) fn new_join_pair() -> Result<(Zeroizing<[u8; 32]>, [u8; 32]), IdentityError> {
    let secret = Zeroizing::new(random_bytes::<32>()?);
    let public = public_of(&secret);
    Ok((secret, public))
}

pub(crate) fn public_of(secret: &[u8; 32]) -> [u8; 32] {
    PublicKey::from(&StaticSecret::from(*secret)).to_bytes()
}

/// The AEAD key. A low-order key (an all-zero DH output) is `BadGrant`.
fn aead_key(
    shared: &SharedSecret,
    ephemeral_public: &[u8; 32],
    join_key: &[u8; 32],
) -> Result<Zeroizing<[u8; 32]>, IdentityError> {
    if !shared.was_contributory() {
        return Err(IdentityError::BadGrant);
    }
    let mut hasher = blake3::Hasher::new_derive_key(KEY_CONTEXT);
    hasher.update(shared.as_bytes());
    hasher.update(ephemeral_public);
    hasher.update(join_key);
    Ok(Zeroizing::new(*hasher.finalize().as_bytes()))
}

fn cipher(key: &[u8; 32]) -> Result<XChaCha20Poly1305, IdentityError> {
    XChaCha20Poly1305::new_from_slice(key).map_err(|_| IdentityError::BadGrant)
}

/// `secret` sealed to `join_key` for `request_id`, with a fresh ephemeral key and nonce.
pub(crate) fn seal(
    secret: &[u8; 32],
    join_key: &[u8; 32],
    request_id: &str,
) -> Result<Vec<u8>, IdentityError> {
    let ephemeral = Zeroizing::new(random_bytes::<32>()?);
    seal_with(
        secret,
        join_key,
        request_id,
        &ephemeral,
        random_bytes::<24>()?,
    )
}

/// [`seal`] with the ephemeral secret and the nonce given.
pub(crate) fn seal_with(
    secret: &[u8; 32],
    join_key: &[u8; 32],
    request_id: &str,
    ephemeral: &[u8; 32],
    nonce: [u8; 24],
) -> Result<Vec<u8>, IdentityError> {
    let ephemeral = StaticSecret::from(*ephemeral);
    let ephemeral_public = PublicKey::from(&ephemeral).to_bytes();
    let shared = ephemeral.diffie_hellman(&PublicKey::from(*join_key));
    let key = aead_key(&shared, &ephemeral_public, join_key)?;
    let sealed = cipher(&key)?
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: secret,
                aad: request_id.as_bytes(),
            },
        )
        .map_err(|_| IdentityError::BadGrant)?;
    let mut out = Vec::with_capacity(SEALED_LEN);
    out.extend_from_slice(&ephemeral_public);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// The user secret in `sealed`, opened with the one-time secret of the request. Anything that
/// does not open is `BadGrant`.
pub(crate) fn open(
    sealed: &[u8],
    join_secret: &[u8; 32],
    request_id: &str,
) -> Result<Zeroizing<[u8; 32]>, IdentityError> {
    let bad = || IdentityError::BadGrant;
    if sealed.len() != SEALED_LEN {
        return Err(bad());
    }
    let ephemeral_public: [u8; 32] = sealed[..32].try_into().map_err(|_| bad())?;
    let nonce: [u8; 24] = sealed[32..56].try_into().map_err(|_| bad())?;
    let join = StaticSecret::from(*join_secret);
    let join_key = PublicKey::from(&join).to_bytes();
    let shared = join.diffie_hellman(&PublicKey::from(ephemeral_public));
    let key = aead_key(&shared, &ephemeral_public, &join_key)?;
    let plain = cipher(&key)?
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &sealed[56..],
                aad: request_id.as_bytes(),
            },
        )
        .map_err(|_| bad())?;
    let plain = Zeroizing::new(plain);
    let secret = <[u8; 32]>::try_from(&plain[..]).map_err(|_| bad())?;
    Ok(Zeroizing::new(secret))
}
