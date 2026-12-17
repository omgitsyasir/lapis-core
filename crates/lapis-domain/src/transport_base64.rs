//! RFC 4648 §4 standard base64, the encoding of a message handed to or taken from a friend
//! transport: padded when written, padded or unpadded when read
//! (`protocol/v1/lapis-identity.md` §16.3).

use crate::{DocumentFormatError, MAX_WIRE_BYTES};

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
/// The longest text that can decode to [`MAX_WIRE_BYTES`].
const MAX_TEXT_BYTES: usize = MAX_WIRE_BYTES.div_ceil(3) * 4;

/// `bytes` as standard base64 with padding.
pub fn transport_base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let mut group = [0u8; 3];
        group[..chunk.len()].copy_from_slice(chunk);
        let n = (u32::from(group[0]) << 16) | (u32::from(group[1]) << 8) | u32::from(group[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The bytes of `text`. A decoded length over [`MAX_WIRE_BYTES`] is `TooLarge`; wrong padding,
/// other characters and trailing bits that are not zero are `Invalid`.
pub fn transport_base64_decode(text: &str) -> Result<Vec<u8>, DocumentFormatError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(DocumentFormatError::TooLarge {
            bytes: text.len() / 4 * 3,
        });
    }
    let body = text.trim_end_matches('=');
    let padding = text.len() - body.len();
    if padding > 2 || (padding > 0 && !text.len().is_multiple_of(4)) {
        return Err(DocumentFormatError::whole());
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for ch in body.bytes() {
        let value = ALPHABET
            .iter()
            .position(|letter| *letter == ch)
            .ok_or_else(DocumentFormatError::whole)?;
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    if bits >= 6 || buffer != 0 {
        return Err(DocumentFormatError::whole());
    }
    if out.len() > MAX_WIRE_BYTES {
        return Err(DocumentFormatError::TooLarge { bytes: out.len() });
    }
    Ok(out)
}

#[cfg(test)]
#[path = "transport_base64_tests.rs"]
mod tests;
