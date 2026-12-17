//! Checks an avatar's header without decoding a pixel (`protocol/v1/lapis-identity.md` §11).
//! The bytes are never rendered here: the size, the magic and the dimensions are read, and the
//! hash computed.

use crate::{
    AVATAR_MAX_BYTES, AVATAR_MAX_DIMENSION, AvatarFormat, AvatarProblem, DocumentFormatError,
};

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// What the header of an avatar says, and its BLAKE3 hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvatarInfo {
    pub format: AvatarFormat,
    pub width: u32,
    pub height: u32,
    pub size: u32,
    /// BLAKE3 of the bytes, 64 lower-case hex digits.
    pub hash: String,
}

fn le16(b: &[u8]) -> u32 {
    u32::from(b[0]) | (u32::from(b[1]) << 8)
}

fn le24(b: &[u8]) -> u32 {
    le16(b) | (u32::from(b[2]) << 16)
}

fn le32(b: &[u8]) -> u32 {
    le24(b) | (u32::from(b[3]) << 24)
}

/// Width and height of a PNG: the signature, then a first chunk `IHDR` of 13 bytes.
fn png(bytes: &[u8]) -> Result<(u32, u32), AvatarProblem> {
    let head = bytes.get(..24).ok_or(AvatarProblem::Truncated)?;
    if head[8..12] != [0, 0, 0, 13] || &head[12..16] != b"IHDR" {
        return Err(AvatarProblem::BadMagic);
    }
    let be = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    Ok((be(&head[16..20]), be(&head[20..24])))
}

/// Width and height of a still WebP: `RIFF`, a size that matches the data, `WEBP`, then the
/// first chunk (`VP8 `, `VP8L` or `VP8X`).
fn webp(bytes: &[u8]) -> Result<(u32, u32), AvatarProblem> {
    let head = bytes.get(..20).ok_or(AvatarProblem::Truncated)?;
    let riff = le32(&head[4..8]) as usize;
    match riff.cmp(&(bytes.len() - 8)) {
        std::cmp::Ordering::Greater => return Err(AvatarProblem::Truncated),
        std::cmp::Ordering::Less => return Err(AvatarProblem::BadMagic),
        std::cmp::Ordering::Equal => {}
    }
    let data = &bytes[20..];
    if le32(&head[16..20]) as usize > data.len() {
        return Err(AvatarProblem::Truncated);
    }
    let need = |n: usize| data.get(..n).ok_or(AvatarProblem::Truncated);
    match &head[12..16] {
        b"VP8 " => {
            let d = need(10)?;
            if d[0] & 1 != 0 || d[3..6] != [0x9D, 0x01, 0x2A] {
                return Err(AvatarProblem::BadMagic);
            }
            Ok((le16(&d[6..8]) & 0x3FFF, le16(&d[8..10]) & 0x3FFF))
        }
        b"VP8L" => {
            let d = need(5)?;
            if d[0] != 0x2F {
                return Err(AvatarProblem::BadMagic);
            }
            let bits = le32(&d[1..5]);
            Ok(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1))
        }
        b"VP8X" => {
            let d = need(10)?;
            if d[0] & 0x02 != 0 {
                return Err(AvatarProblem::Unsupported);
            }
            Ok((le24(&d[4..7]) + 1, le24(&d[7..10]) + 1))
        }
        _ => Err(AvatarProblem::Unsupported),
    }
}

/// The format, size and hash of `bytes` when they are a PNG or still WebP of at most 256 KiB
/// and 512 by 512 pixels. Only headers are read.
pub fn inspect_avatar(bytes: &[u8]) -> Result<AvatarInfo, DocumentFormatError> {
    inspect(bytes).map_err(DocumentFormatError::Avatar)
}

fn inspect(bytes: &[u8]) -> Result<AvatarInfo, AvatarProblem> {
    if bytes.len() > AVATAR_MAX_BYTES {
        return Err(AvatarProblem::TooLarge);
    }
    let (format, (width, height)) = if bytes.starts_with(&PNG_SIGNATURE) {
        (AvatarFormat::Png, png(bytes)?)
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        (AvatarFormat::Webp, webp(bytes)?)
    } else {
        return Err(AvatarProblem::BadMagic);
    };
    let fits = |side: u32| (1..=AVATAR_MAX_DIMENSION).contains(&side);
    if !fits(width) || !fits(height) {
        return Err(AvatarProblem::Dimensions);
    }
    let size = u32::try_from(bytes.len()).map_err(|_| AvatarProblem::TooLarge)?;
    Ok(AvatarInfo {
        format,
        width,
        height,
        size,
        hash: blake3::hash(bytes).to_hex().to_string(),
    })
}

#[cfg(test)]
#[path = "document_avatar_tests.rs"]
mod tests;
