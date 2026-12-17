use super::*;
use crate::{KIND_AVATAR_CHUNK, KIND_PROFILE};

fn user(n: u8) -> UserId {
    UserId::from_public_key(&[n; 32])
}

/// An envelope of exactly `target` serialized bytes: the largest, for `MAX_ENVELOPE_BYTES`.
fn envelope_of_size(target: usize) -> SignedEnvelope {
    let mut length = target * 3 / 4 - 200;
    loop {
        let envelope =
            SignedEnvelope::new(KIND_AVATAR_CHUNK, user(1), &vec![b'x'; length], &[7; 64]);
        let size = serde_json::to_vec(&envelope).unwrap().len();
        if size == target {
            return envelope;
        }
        // Whole base64url groups change the size by 4; steps of one byte by 1 or 2.
        assert!(size < target, "overshot: {size}");
        length += 1;
    }
}

fn small() -> SignedEnvelope {
    SignedEnvelope::new(KIND_PROFILE, user(2), b"{\"a\":1}", &[1; 64])
}

#[test]
fn worst_case_fits() {
    let envelope = envelope_of_size(MAX_ENVELOPE_BYTES);
    let inner = encode_envelope(&envelope).unwrap();
    assert_eq!(inner.len(), 34_816);
    let wrapped = encode_forward(&user(9), &inner).unwrap();
    assert!(wrapped.len() <= MAX_WIRE_BYTES, "{}", wrapped.len());
    assert!(wrapped.len() > 46_000);
    match parse_wire(&wrapped).unwrap() {
        Wire::Forward { to, message } => {
            assert_eq!(to, user(9));
            assert_eq!(message, inner);
            assert_eq!(parse_wire(&message).unwrap(), Wire::Envelope(envelope));
        }
        other => panic!("not a forward: {other:?}"),
    }
    // 46 KiB as base64 is the 62,806 characters of the contract.
    let largest = vec![0u8; MAX_WIRE_BYTES];
    assert_eq!(base64url_encode(&largest).len(), 62_806);
    // Over the cap, the body is refused before it is read.
    let over = vec![b' '; MAX_WIRE_BYTES + 1];
    assert_eq!(
        parse_wire(&over),
        Err(DocumentFormatError::TooLarge { bytes: 47_105 })
    );
    // An inner message over 34 KiB can't be forwarded.
    assert!(matches!(
        encode_forward(&user(9), &vec![b'x'; MAX_ENVELOPE_BYTES + 1]),
        Err(DocumentFormatError::TooLarge { .. })
    ));
    // An envelope over 34 KiB is refused by the encoder.
    let big = SignedEnvelope::new(KIND_PROFILE, user(1), &vec![b'x'; 26_300], &[7; 64]);
    assert!(encode_envelope(&big).is_err());
}

#[test]
fn an_unsigned_wrapper_with_a_bad_to_is_invalid() {
    let inner = encode_envelope(&small()).unwrap();
    let good = encode_forward(&user(3), &inner).unwrap();
    let text = String::from_utf8(good).unwrap();
    let bad_to = text.replace(user(3).as_str(), "not-a-user-id");
    assert_eq!(
        parse_wire(bad_to.as_bytes()),
        Err(DocumentFormatError::at("/to"))
    );
    let bad_message = text.replace("\"message\":\"", "\"message\":\"!");
    assert_eq!(
        parse_wire(bad_message.as_bytes()),
        Err(DocumentFormatError::at("/message"))
    );
    assert!(parse_wire(br#"{"kind":"forward","to":"x"}"#).is_err());
    let empty = format!(r#"{{"kind":"forward","to":"{}","message":""}}"#, user(3));
    assert_eq!(
        parse_wire(empty.as_bytes()),
        Err(DocumentFormatError::at("/message"))
    );
    // The wrapper has no signature member.
    assert!(!text.contains("sig"));
}

#[test]
fn a_last_seen_hint_round_trips() {
    let hint = LastSeenHint::new(user(4), 99);
    let bytes = encode_last_seen(&hint).unwrap();
    assert_eq!(parse_wire(&bytes).unwrap(), Wire::LastSeen(hint));
    let negative = br#"{"kind":"lastSeen","about":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","lastSeenMs":-1}"#;
    assert!(parse_wire(negative).is_err());
    let mut bad = LastSeenHint::new(user(4), 1);
    bad.last_seen_ms = -5;
    assert!(encode_last_seen(&bad).is_err());
}

#[test]
fn an_envelope_round_trips_and_garbage_is_invalid() {
    let envelope = small();
    let bytes = encode_envelope(&envelope).unwrap();
    assert_eq!(parse_wire(&bytes).unwrap(), Wire::Envelope(envelope));
    // Kinds this build does not know still parse as envelopes: someone else handles them.
    let hello = SignedEnvelope::new("hello", user(2), b"{}", &[1; 64]);
    let bytes = encode_envelope(&hello).unwrap();
    assert!(matches!(parse_wire(&bytes), Ok(Wire::Envelope(e)) if e.kind == "hello"));
    for junk in [
        &b""[..],
        b"not json",
        b"[]",
        b"{}",
        br#"{"kind":"profile"}"#,
        br#"{"kind":7}"#,
        br#"{"kind":"profile","userId":"x","payload":"e30","sig":"x"}"#,
    ] {
        assert!(
            matches!(parse_wire(junk), Err(DocumentFormatError::Invalid { .. })),
            "{}",
            String::from_utf8_lossy(junk)
        );
    }
}
