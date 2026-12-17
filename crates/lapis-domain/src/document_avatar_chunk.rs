//! The frame of an `avatarChunk` payload (`protocol/v1/lapis-identity.md` §11.3): a compact
//! JSON header, one `0x0A` byte, then the raw bytes. The bytes are not base64url inside JSON,
//! because the envelope encodes the payload once already and a second layer would push 24 KiB
//! of data over the 34 KiB limit.

use serde::{Deserialize, Serialize};

use crate::document_kind::is_hex;
use crate::{CHUNK_BYTES, DocumentFormatError, Hlc, MAX_CHUNKS};

/// The header of a chunk: `{version, issuedAtMs}` as every payload has, and where it belongs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChunkHeader {
    pub version: String,
    pub issued_at_ms: i64,
    /// The BLAKE3 hash of the whole avatar, 64 lower-case hex digits.
    pub hash: String,
    pub index: u32,
    pub count: u32,
}

impl ChunkHeader {
    /// Every member at fault, as JSON Pointers.
    pub fn check(&self) -> Result<(), DocumentFormatError> {
        let mut paths = Vec::new();
        if self.version.parse::<Hlc>().is_err() {
            paths.push("/version".to_owned());
        }
        if !is_hex(&self.hash, 64) {
            paths.push("/hash".to_owned());
        }
        if self.count == 0 || self.count as usize > MAX_CHUNKS {
            paths.push("/count".to_owned());
        }
        if self.index >= self.count {
            paths.push("/index".to_owned());
        }
        if paths.is_empty() {
            Ok(())
        } else {
            Err(DocumentFormatError::Invalid { paths })
        }
    }
}

/// The payload bytes of a chunk: header, `0x0A`, `raw`. `raw` is 1 to 24576 bytes.
pub fn encode_chunk_payload(
    header: &ChunkHeader,
    raw: &[u8],
) -> Result<Vec<u8>, DocumentFormatError> {
    header.check()?;
    if raw.is_empty() || raw.len() > CHUNK_BYTES {
        return Err(DocumentFormatError::at("/bytes"));
    }
    let mut out = serde_json::to_vec(header).map_err(|_| DocumentFormatError::whole())?;
    out.push(b'\n');
    out.extend_from_slice(raw);
    Ok(out)
}

/// The header and the raw bytes of a chunk payload; the header is checked.
pub fn decode_chunk_payload(bytes: &[u8]) -> Result<(ChunkHeader, &[u8]), DocumentFormatError> {
    let split = bytes
        .iter()
        .position(|b| *b == b'\n')
        .ok_or_else(DocumentFormatError::whole)?;
    let header: ChunkHeader =
        serde_json::from_slice(&bytes[..split]).map_err(|_| DocumentFormatError::whole())?;
    header.check()?;
    let raw = &bytes[split + 1..];
    if raw.is_empty() || raw.len() > CHUNK_BYTES {
        return Err(DocumentFormatError::at("/bytes"));
    }
    Ok((header, raw))
}

/// `bytes` in pieces of at most [`CHUNK_BYTES`].
pub fn split_chunks(bytes: &[u8]) -> Vec<&[u8]> {
    bytes.chunks(CHUNK_BYTES).collect()
}

/// The pieces joined back.
pub fn join_chunks<'a>(chunks: impl IntoIterator<Item = &'a [u8]>) -> Vec<u8> {
    chunks.into_iter().flatten().copied().collect()
}

#[cfg(test)]
#[path = "document_avatar_chunk_tests.rs"]
mod tests;
