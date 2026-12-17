use super::*;
use crate::{MAX_ENVELOPE_BYTES, SignedEnvelope, UserId};

const NOW: i64 = 1_700_000_000_000;

fn meta(version: Hlc, issued: i64) -> DocMeta {
    DocMeta {
        version: version.to_string(),
        issued_at_ms: issued,
    }
}

fn wall(ms: i64) -> Hlc {
    Hlc::new(u64::try_from(ms).unwrap(), 0)
}

fn envelope_of(payload_len: usize) -> usize {
    let user = UserId::from_public_key(&[7; 32]);
    let payload = vec![b'a'; payload_len];
    let longest = KIND_KEY_ROTATION_ACCEPT;
    let envelope = SignedEnvelope::new(longest, user, &payload, &[0u8; 64]);
    serde_json::to_vec(&envelope).unwrap().len()
}

#[test]
fn limits_and_times() {
    assert_eq!(MAX_WIRE_BYTES, 47_104);
    assert_eq!(MAX_DOCUMENT_PAYLOAD_BYTES, 25_000);
    // The largest payload, in the longest kind, still fits the envelope limit.
    assert!(envelope_of(MAX_DOCUMENT_PAYLOAD_BYTES) <= MAX_ENVELOPE_BYTES);
    assert_eq!(MAX_ENVELOPE_BYTES, 34_816);
    assert!(check_payload_size(MAX_DOCUMENT_PAYLOAD_BYTES).is_ok());
    assert_eq!(
        check_payload_size(MAX_DOCUMENT_PAYLOAD_BYTES + 1),
        Err(DocumentFormatError::TooLarge { bytes: 25_001 })
    );

    let ten_minutes = FUTURE_SKEW_MS;
    // Exactly ten minutes ahead is accepted; one millisecond more is not.
    let ok = meta(wall(NOW), NOW + ten_minutes);
    assert_eq!(ok.check(NOW), Ok(wall(NOW)));
    let late = meta(wall(NOW), NOW + ten_minutes + 1);
    assert_eq!(late.check(NOW), Err(DocumentFormatError::at("/issuedAtMs")));
    // The wall of the version is held to the same rule.
    let edge = meta(wall(NOW + ten_minutes), NOW);
    assert!(edge.check(NOW).is_ok());
    let ahead = meta(wall(NOW + ten_minutes + 1), NOW);
    assert_eq!(ahead.check(NOW), Err(DocumentFormatError::at("/version")));
    // Both at once name both paths.
    let both = meta(wall(NOW + ten_minutes + 1), NOW + ten_minutes + 1);
    assert_eq!(
        both.check(NOW),
        Err(DocumentFormatError::Invalid {
            paths: vec!["/issuedAtMs".into(), "/version".into()]
        })
    );
    // A hostile version that would pin a cache forever, and malformed texts.
    let hostile = DocMeta {
        version: "9999999999999999-999999".into(),
        issued_at_ms: NOW,
    };
    assert_eq!(hostile.check(NOW), Err(DocumentFormatError::at("/version")));
    for text in [
        "",
        "1-2",
        "abc",
        "0000000000000000_000000",
        "1700000000000-1",
    ] {
        let bad = DocMeta {
            version: text.into(),
            issued_at_ms: NOW,
        };
        assert_eq!(bad.check(NOW), Err(DocumentFormatError::at("/version")));
    }
}

#[test]
fn the_five_documents_are_told_from_other_messages() {
    for kind in DocumentKind::ALL {
        assert!(DocumentKind::is_document(kind.as_str()));
        assert_eq!(DocumentKind::parse(kind.as_str()), Some(kind));
    }
    for other in [
        KIND_AVATAR_CHUNK,
        KIND_OWN_PRESENCE,
        KIND_RELAY_REQUEST,
        KIND_FRIEND_TOKEN,
        KIND_IDENTITY_SETTINGS,
        KIND_KEY_ROTATION_ACCEPT,
        "forward",
        "hello",
    ] {
        assert!(!DocumentKind::is_document(other), "{other}");
    }
}

#[test]
fn bad_characters_are_controls_and_bidi_controls() {
    for bad in [
        "a\u{0}b",
        "a\nb",
        "\u{202E}x",
        "x\u{2066}",
        "\u{200F}",
        "\u{061C}",
        "\u{7f}",
    ] {
        assert!(has_bad_char(bad), "{bad:?}");
    }
    assert!(!has_bad_char("Zoë 日本 😀 !"));
    assert!(is_hex(&"ab".repeat(32), 64));
    assert!(!is_hex(&"AB".repeat(32), 64));
}
