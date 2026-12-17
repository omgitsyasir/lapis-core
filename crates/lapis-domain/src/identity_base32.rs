//! RFC 4648 Base32 without padding (`protocol/v1/lapis-identity.md` §2).

use crate::IdentityFormatError;

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// The letter case of encoded text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base32Case {
    Lower,
    Upper,
}

/// `bytes` as Base32 text without padding.
pub fn base32_encode(bytes: &[u8], case: Base32Case) -> String {
    let mut out = String::with_capacity((bytes.len() * 8).div_ceil(5));
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for byte in bytes {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(letter((buffer >> bits) & 31, case));
        }
        buffer &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(letter((buffer << (5 - bits)) & 31, case));
    }
    out
}

fn letter(index: u32, case: Base32Case) -> char {
    let upper = ALPHABET[index as usize & 31] as char;
    match case {
        Base32Case::Upper => upper,
        Base32Case::Lower => upper.to_ascii_lowercase(),
    }
}

/// The bytes of Base32 `text`. Case, spaces and `-` are ignored; any other character, and
/// trailing bits that are not zero, are refused.
pub fn base32_decode(text: &str) -> Result<Vec<u8>, IdentityFormatError> {
    let mut out = Vec::with_capacity(text.len() * 5 / 8);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for ch in text.chars() {
        if ch == ' ' || ch == '-' {
            continue;
        }
        let upper = ch.to_ascii_uppercase();
        let value = ALPHABET
            .iter()
            .position(|letter| *letter as char == upper)
            .ok_or(IdentityFormatError::BadBase32)?;
        buffer = (buffer << 5) | value as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    // Fewer than 5 leftover bits is canonical; they must be zero. A leftover of 5 or more
    // bits would mean a whole extra character, which no encoder produces.
    if bits >= 5 || buffer != 0 {
        return Err(IdentityFormatError::BadBase32);
    }
    Ok(out)
}

#[cfg(test)]
#[path = "identity_base32_tests.rs"]
mod tests;
