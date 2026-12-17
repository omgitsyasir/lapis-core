use super::*;
use crate::{KIND_AVATAR_CHUNK, MAX_ENVELOPE_BYTES, SignedEnvelope, UserId};

fn header(index: u32, count: u32) -> ChunkHeader {
    ChunkHeader {
        version: Hlc::new(1_700_000_000_000, 4).to_string(),
        issued_at_ms: 1_700_000_000_000,
        hash: "ab".repeat(32),
        index,
        count,
    }
}

#[test]
fn max_chunk_envelope_fits() {
    let raw = vec![0xFFu8; CHUNK_BYTES];
    let payload = encode_chunk_payload(&header(11, 12), &raw).unwrap();
    // The user id is 52 characters and the signature 86, as in a real envelope.
    let user = UserId::from_public_key(&[3; 32]);
    let envelope = SignedEnvelope::new(KIND_AVATAR_CHUNK, user, &payload, &[0xFF; 64]);
    assert_eq!(envelope.sig.len(), 86);
    assert_eq!(envelope.user_id.as_str().len(), 52);
    let bytes = serde_json::to_vec(&envelope).unwrap();
    assert!(bytes.len() <= MAX_ENVELOPE_BYTES, "{}", bytes.len());
    assert!(envelope.check().is_ok());
    // The same data as base64url inside JSON would not have fit.
    let doubled = crate::base64url_encode(crate::base64url_encode(&raw).as_bytes());
    assert!(doubled.len() > MAX_ENVELOPE_BYTES);
}

#[test]
fn the_frame_is_a_header_line_and_the_raw_bytes() {
    let raw = [0u8, 10, 13, 10, 255];
    let payload = encode_chunk_payload(&header(0, 2), &raw).unwrap();
    let newlines: Vec<usize> = payload
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(|(i, _)| i)
        .collect();
    // The raw bytes hold two newlines of their own; the first is the frame's.
    assert_eq!(newlines.len(), 3);
    let split = newlines[0];
    assert!(!payload[..split].contains(&b'\n'));
    assert_eq!(&payload[split + 1..], raw);
    let (head, back) = decode_chunk_payload(&payload).unwrap();
    assert_eq!(head, header(0, 2));
    assert_eq!(back, raw);
    let text = std::str::from_utf8(&payload[..split]).unwrap();
    assert!(text.starts_with('{') && text.ends_with('}'));
    assert!(text.contains("\"version\"") && text.contains("\"issuedAtMs\""));
}

#[test]
fn bad_chunks_are_refused() {
    let raw = vec![1u8; CHUNK_BYTES];
    assert!(encode_chunk_payload(&header(0, 1), &raw).is_ok());
    let too_big = vec![1u8; CHUNK_BYTES + 1];
    assert!(encode_chunk_payload(&header(0, 1), &too_big).is_err());
    assert!(encode_chunk_payload(&header(0, 1), &[]).is_err());
    assert!(encode_chunk_payload(&header(1, 1), &[1]).is_err());
    assert!(encode_chunk_payload(&header(0, 13), &[1]).is_err());
    assert!(encode_chunk_payload(&header(12, 12), &[1]).is_err());
    assert!(encode_chunk_payload(&header(0, 0), &[1]).is_err());
    let mut upper = header(0, 1);
    upper.hash = "AB".repeat(32);
    assert_eq!(
        encode_chunk_payload(&upper, &[1]),
        Err(DocumentFormatError::at("/hash"))
    );
    let mut short = header(0, 1);
    short.hash = "ab".repeat(31);
    assert!(encode_chunk_payload(&short, &[1]).is_err());
}

#[test]
fn a_decoded_frame_is_checked_too() {
    let frame = |head: &str, raw: &[u8]| {
        let mut out = head.as_bytes().to_vec();
        out.push(b'\n');
        out.extend_from_slice(raw);
        out
    };
    let hash = "ab".repeat(32);
    let ok = format!(
        r#"{{"version":"0000000000000001-000000","issuedAtMs":1,"hash":"{hash}","index":0,"count":1}}"#
    );
    assert!(decode_chunk_payload(&frame(&ok, &[1])).is_ok());
    // No version.
    let no_version = format!(r#"{{"issuedAtMs":1,"hash":"{hash}","index":0,"count":1}}"#);
    assert!(decode_chunk_payload(&frame(&no_version, &[1])).is_err());
    // No newline at all, no bytes after it, too many bytes, count 13.
    assert!(decode_chunk_payload(ok.as_bytes()).is_err());
    assert!(decode_chunk_payload(&frame(&ok, &[])).is_err());
    assert!(decode_chunk_payload(&frame(&ok, &vec![0; CHUNK_BYTES + 1])).is_err());
    let count13 = ok.replace("\"count\":1", "\"count\":13");
    assert!(decode_chunk_payload(&frame(&count13, &[1])).is_err());
    let not_hex = ok.replace(&hash, &"zz".repeat(32));
    assert!(decode_chunk_payload(&frame(&not_hex, &[1])).is_err());
    assert!(decode_chunk_payload(&frame("not json", &[1])).is_err());
    // Members this build does not know are ignored.
    let extra = ok.replace("\"count\":1", "\"count\":1,\"more\":true");
    assert!(decode_chunk_payload(&frame(&extra, &[1])).is_ok());
}

#[test]
fn an_avatar_of_256_kib_splits_into_11_chunks_and_joins_back() {
    let avatar: Vec<u8> = (0..262_144usize).map(|i| (i * 7 % 256) as u8).collect();
    let chunks = split_chunks(&avatar);
    assert_eq!(chunks.len(), 11);
    assert!(chunks.len() <= MAX_CHUNKS);
    assert!(chunks[..10].iter().all(|c| c.len() == CHUNK_BYTES));
    assert_eq!(chunks[10].len(), 262_144 - 10 * CHUNK_BYTES);
    assert_eq!(join_chunks(chunks.iter().copied()), avatar);
    assert!(split_chunks(&[]).is_empty());
    assert_eq!(split_chunks(&[1; CHUNK_BYTES]).len(), 1);
    assert_eq!(split_chunks(&[1; CHUNK_BYTES + 1]).len(), 2);
}
