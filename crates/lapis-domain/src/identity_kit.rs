//! The recovery kit's byte layout and text form (`protocol/v1/lapis-identity.md` §8). The domain
//! holds no crypto: the engine derives the key and seals the plaintext.

use crate::{Base32Case, IdentityFormatError, base32_decode, base32_encode, base64url_decode};

/// The first bytes of every kit.
pub const KIT_MAGIC: &[u8; 12] = b"lapis-kit-v1";
/// Argon2id version 0x13.
pub const KDF_ARGON2ID: u8 = 1;
/// Bytes before the ciphertext; also the AEAD's associated data.
pub const KIT_HEADER_LEN: usize = 59;
/// The size of the sealed secret: 40 plaintext bytes and the 16-byte tag.
pub const KIT_CIPHERTEXT_LEN: usize = 56;
/// The size of a kit.
pub const KIT_LEN: usize = KIT_HEADER_LEN + KIT_CIPHERTEXT_LEN;
/// The plaintext: the 32-byte secret key and `createdAtMs` as i64 LE.
pub const KIT_PLAINTEXT_LEN: usize = 40;
/// The most bytes a kit may have.
pub const MAX_KIT_BYTES: usize = 128;

const CHECK_DOMAIN: &[u8] = b"lapis-kit-check-v1\0";

/// Argon2id cost parameters, kept in the kit's header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    /// Memory, in KiB.
    pub m_kib: u32,
    pub t: u8,
    pub p: u8,
}

impl KdfParams {
    /// What a kit made by this build uses: 64 MiB, 3 passes, 1 lane.
    pub const CONTRACT: KdfParams = KdfParams {
        m_kib: 65_536,
        t: 3,
        p: 1,
    };

    fn within_bounds(self) -> bool {
        (8..=1_048_576).contains(&self.m_kib)
            && (1..=10).contains(&self.t)
            && (1..=4).contains(&self.p)
    }
}

/// The header of a kit: everything before the ciphertext.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KitHeader {
    pub params: KdfParams,
    pub salt: [u8; 16],
    pub nonce: [u8; 24],
}

impl KitHeader {
    /// The header of a whole kit. The length, magic, KDF id and cost bounds are checked here,
    /// before any KDF runs.
    pub fn parse(kit: &[u8]) -> Result<Self, IdentityFormatError> {
        if kit.len() != KIT_LEN || &kit[..12] != KIT_MAGIC || kit[12] != KDF_ARGON2ID {
            return Err(IdentityFormatError::BadKit);
        }
        let params = KdfParams {
            m_kib: u32::from_le_bytes([kit[13], kit[14], kit[15], kit[16]]),
            t: kit[17],
            p: kit[18],
        };
        if !params.within_bounds() {
            return Err(IdentityFormatError::BadKit);
        }
        let mut salt = [0u8; 16];
        salt.copy_from_slice(&kit[19..35]);
        let mut nonce = [0u8; 24];
        nonce.copy_from_slice(&kit[35..59]);
        Ok(Self {
            params,
            salt,
            nonce,
        })
    }

    /// The 59 header bytes.
    pub fn to_bytes(&self) -> [u8; KIT_HEADER_LEN] {
        let mut out = [0u8; KIT_HEADER_LEN];
        out[..12].copy_from_slice(KIT_MAGIC);
        out[12] = KDF_ARGON2ID;
        out[13..17].copy_from_slice(&self.params.m_kib.to_le_bytes());
        out[17] = self.params.t;
        out[18] = self.params.p;
        out[19..35].copy_from_slice(&self.salt);
        out[35..59].copy_from_slice(&self.nonce);
        out
    }
}

/// The header followed by `ciphertext` (56 bytes), or a bad header or ciphertext.
pub fn assemble_kit(header: &KitHeader, ciphertext: &[u8]) -> Result<Vec<u8>, IdentityFormatError> {
    if ciphertext.len() != KIT_CIPHERTEXT_LEN || !header.params.within_bounds() {
        return Err(IdentityFormatError::BadKit);
    }
    let mut out = header.to_bytes().to_vec();
    out.extend_from_slice(ciphertext);
    Ok(out)
}

/// The sealed part of a kit.
pub fn kit_ciphertext(kit: &[u8]) -> Result<&[u8], IdentityFormatError> {
    KitHeader::parse(kit)?;
    Ok(&kit[KIT_HEADER_LEN..])
}

/// The plaintext that is sealed: the secret key and `created_at_ms`.
pub fn kit_plaintext(secret: &[u8; 32], created_at_ms: i64) -> [u8; KIT_PLAINTEXT_LEN] {
    let mut out = [0u8; KIT_PLAINTEXT_LEN];
    out[..32].copy_from_slice(secret);
    out[32..].copy_from_slice(&created_at_ms.to_le_bytes());
    out
}

/// The inverse of [`kit_plaintext`].
pub fn parse_kit_plaintext(plain: &[u8]) -> Result<([u8; 32], i64), IdentityFormatError> {
    if plain.len() != KIT_PLAINTEXT_LEN {
        return Err(IdentityFormatError::BadKit);
    }
    let mut secret = [0u8; 32];
    secret.copy_from_slice(&plain[..32]);
    let mut at = [0u8; 8];
    at.copy_from_slice(&plain[32..]);
    Ok((secret, i64::from_le_bytes(at)))
}

fn checksum(bytes: &[u8]) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(CHECK_DOMAIN);
    hasher.update(bytes);
    let digest = hasher.finalize();
    // 20 bits: the first 4 characters of the encoding of 3 bytes.
    base32_encode(&digest.as_bytes()[..3], Base32Case::Upper)[..4].to_owned()
}

/// The text form of kit bytes: Base32 upper case plus a 4-character checksum, in groups of 4
/// joined by `-`.
pub fn kit_to_text(kit: &[u8]) -> String {
    let mut text = base32_encode(kit, Base32Case::Upper);
    text.push_str(&checksum(kit));
    let groups: Vec<&str> = text
        .as_bytes()
        .chunks(4)
        .filter_map(|chunk| std::str::from_utf8(chunk).ok())
        .collect();
    groups.join("-")
}

/// The kit bytes of a text form. Case, spaces and `-` are ignored; the checksum must match.
pub fn kit_from_text(text: &str) -> Result<Vec<u8>, IdentityFormatError> {
    let normalized: String = text
        .chars()
        .filter(|c| *c != ' ' && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if normalized.len() < 5 || !normalized.is_char_boundary(normalized.len() - 4) {
        return Err(IdentityFormatError::BadKit);
    }
    let (body, check) = normalized.split_at(normalized.len() - 4);
    let kit = base32_decode(body).map_err(|_| IdentityFormatError::BadKit)?;
    if kit.len() != KIT_LEN || checksum(&kit) != check {
        return Err(IdentityFormatError::BadKit);
    }
    Ok(kit)
}

/// Kit bytes from either the text form or base64url of the bytes.
pub fn kit_from_input(input: &str) -> Result<Vec<u8>, IdentityFormatError> {
    let input = input.trim();
    match base64url_decode(input) {
        Ok(bytes) if bytes.len() == KIT_LEN => Ok(bytes),
        _ => kit_from_text(input),
    }
}

#[cfg(test)]
#[path = "identity_kit_tests.rs"]
mod tests;
