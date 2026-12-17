//! RFC 4648 §5 base64url without padding (`protocol/v1/lapis-identity.md` §2).

use crate::IdentityFormatError;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// `bytes` as base64url text without padding.
pub fn base64url_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity((bytes.len() * 4).div_ceil(3));
    for chunk in bytes.chunks(3) {
        let mut group = [0u8; 3];
        group[..chunk.len()].copy_from_slice(chunk);
        let n = (u32::from(group[0]) << 16) | (u32::from(group[1]) << 8) | u32::from(group[2]);
        for i in 0..=chunk.len() {
            out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// The bytes of base64url `text`. Padding, `+`, `/`, whitespace and trailing bits that are
/// not zero are refused.
pub fn base64url_decode(text: &str) -> Result<Vec<u8>, IdentityFormatError> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for ch in text.bytes() {
        let value = ALPHABET
            .iter()
            .position(|letter| *letter == ch)
            .ok_or(IdentityFormatError::BadBase64)?;
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    // One leftover character (6 bits) can never come from an encoder.
    if bits >= 6 || buffer != 0 {
        return Err(IdentityFormatError::BadBase64);
    }
    Ok(out)
}

#[cfg(test)]
#[path = "identity_base64url_tests.rs"]
mod tests;
