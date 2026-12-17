//! The recovery kit's cryptography (`protocol/v1/lapis-identity.md` §8): Argon2id from the
//! passphrase, then XChaCha20-Poly1305 over the secret key and its creation time. The byte
//! layout and the text form are the domain's.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use lapis_domain::{
    KIT_HEADER_LEN, KdfParams, KitHeader, assemble_kit, kit_ciphertext, kit_plaintext,
    parse_kit_plaintext,
};
use zeroize::Zeroizing;

use super::codes::IdentityError;

/// The fewest characters (Unicode scalar values) of a passphrase.
pub(crate) const MIN_PASSPHRASE_CHARS: usize = 12;

fn derive_key(passphrase: &str, header: &KitHeader) -> Result<Zeroizing<[u8; 32]>, IdentityError> {
    let KdfParams { m_kib, t, p } = header.params;
    let params = Params::new(m_kib, u32::from(t), u32::from(p), Some(32))
        .map_err(|_| IdentityError::BadKit)?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    argon
        .hash_password_into(passphrase.as_bytes(), &header.salt, key.as_mut())
        .map_err(|_| IdentityError::BadKit)?;
    Ok(key)
}

fn cipher(key: &[u8; 32]) -> Result<XChaCha20Poly1305, IdentityError> {
    XChaCha20Poly1305::new_from_slice(key).map_err(|_| IdentityError::BadKit)
}

/// The kit for `secret`, made with `params`, `salt` and `nonce`. The header, which carries
/// the parameters, is the associated data, so they can't be changed afterwards.
pub(crate) fn seal_kit(
    secret: &[u8; 32],
    created_at_ms: i64,
    passphrase: &str,
    params: KdfParams,
    salt: [u8; 16],
    nonce: [u8; 24],
) -> Result<Vec<u8>, IdentityError> {
    let header = KitHeader {
        params,
        salt,
        nonce,
    };
    let key = derive_key(passphrase, &header)?;
    let plain = Zeroizing::new(kit_plaintext(secret, created_at_ms));
    let aad = header.to_bytes();
    let sealed = cipher(&key)?
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &plain[..],
                aad: &aad,
            },
        )
        .map_err(|_| IdentityError::BadKit)?;
    Ok(assemble_kit(&header, &sealed)?)
}

/// The secret key and creation time in `kit`. The parameters come from its header, checked
/// before the key derivation runs, so a hostile header can't make it huge. A wrong passphrase
/// and a damaged kit are the same failure.
pub(crate) fn open_kit(
    kit: &[u8],
    passphrase: &str,
) -> Result<(Zeroizing<[u8; 32]>, i64), IdentityError> {
    let header = KitHeader::parse(kit).map_err(|_| IdentityError::BadKit)?;
    let sealed = kit_ciphertext(kit).map_err(|_| IdentityError::BadKit)?;
    let key = derive_key(passphrase, &header)?;
    let plain = cipher(&key)?
        .decrypt(
            &XNonce::from(header.nonce),
            Payload {
                msg: sealed,
                aad: &kit[..KIT_HEADER_LEN],
            },
        )
        .map_err(|_| IdentityError::BadKit)?;
    let plain = Zeroizing::new(plain);
    let (secret, created_at_ms) = parse_kit_plaintext(&plain).map_err(|_| IdentityError::BadKit)?;
    Ok((Zeroizing::new(secret), created_at_ms))
}
