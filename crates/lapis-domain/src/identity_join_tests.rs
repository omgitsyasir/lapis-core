use super::*;

const FIXTURE: &str = include_str!("../../../protocol/v1/fixtures/identity/join-code.json");

fn record() -> JoinRequestRecord {
    JoinRequestRecord {
        request_id: "00000000-0000-4000-8000-000000000001".into(),
        device_id: "dev-2".into(),
        join_key: crate::base64url_encode(&[5u8; 32]),
        name: "Laptop".into(),
        os: "linux".into(),
        created_at_ms: 1_000,
        expires_at_ms: 1_000 + JOIN_TTL_MS,
    }
}

#[test]
fn the_fixture_code_matches() {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let key: Vec<u8> = (1..=32).collect();
    assert_eq!(
        fixture["joinKeyHex"].as_str().unwrap(),
        key.iter().map(|b| format!("{b:02x}")).collect::<String>()
    );
    let key: [u8; 32] = key.try_into().unwrap();
    assert_eq!(
        crate::base64url_encode(&key),
        fixture["joinKey"].as_str().unwrap()
    );
    let code = join_code(fixture["requestId"].as_str().unwrap(), &key);
    assert_eq!(code, fixture["code"].as_str().unwrap());
}

#[test]
fn a_code_is_ten_base32_characters_as_xxxxx_xxxxx() {
    let code = join_code("00000000-0000-4000-8000-000000000002", &[9u8; 32]);
    assert_eq!(code.len(), 11);
    assert_eq!(code.as_bytes()[5], b'-');
    assert!(
        code.bytes()
            .filter(|b| *b != b'-')
            .all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b))
    );
    // The request id and the key both change it.
    assert_ne!(
        code,
        join_code("00000000-0000-4000-8000-000000000003", &[9u8; 32])
    );
    assert_ne!(
        code,
        join_code("00000000-0000-4000-8000-000000000002", &[8u8; 32])
    );
}

#[test]
fn codes_match_ignores_case_spaces_and_dashes() {
    assert!(codes_match("fnauj5hxto", "FNAUJ-5HXTO"));
    assert!(codes_match(" fnauj 5hxto ", "FNAUJ-5HXTO"));
    assert!(codes_match("FNAUJ-5HXTO", "FNAUJ-5HXTO"));
    assert!(!codes_match("FNAUJ-5HXTP", "FNAUJ-5HXTO"));
    assert!(!codes_match("FNAUJ-5HXT", "FNAUJ-5HXTO"));
    assert!(!codes_match("FNAUJ-5HXTOO", "FNAUJ-5HXTO"));
    assert!(!codes_match("", "FNAUJ-5HXTO"));
}

#[test]
fn a_request_record_has_no_code_member() {
    let json = serde_json::to_value(record()).unwrap();
    let mut keys: Vec<&String> = json.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "createdAtMs",
            "deviceId",
            "expiresAtMs",
            "joinKey",
            "name",
            "os",
            "requestId"
        ]
    );
    assert!(!json.to_string().to_lowercase().contains("code"));
    record().check().unwrap();
}

#[test]
fn a_bad_request_record_is_refused() {
    let cases: [fn(&mut JoinRequestRecord); 8] = [
        |r| r.request_id = "ABCDEF00-0000-4000-8000-000000000001".into(),
        |r| r.request_id = "nope".into(),
        |r| r.join_key = "AAAA".into(),
        |r| r.name = String::new(),
        |r| r.name = "x".repeat(129),
        |r| r.os = "y".repeat(33),
        |r| r.name = " padded ".into(),
        |r| r.name = "bell\u{7}".into(),
    ];
    for (i, change) in cases.into_iter().enumerate() {
        let mut r = record();
        change(&mut r);
        assert!(
            matches!(r.check(), Err(IdentityFormatError::BadJoinRecord { .. })),
            "case {i}"
        );
    }
    let mut r = record();
    r.expires_at_ms = r.created_at_ms;
    assert!(r.check().is_err());
}

#[test]
fn labels_are_trimmed_and_checked() {
    assert_eq!(clean_label("  Desk  ", 32).unwrap(), "Desk");
    assert!(clean_label("   ", 32).is_err());
    assert!(clean_label(&"é".repeat(17), 32).is_err());
    assert!(clean_label("a\nb", 32).is_err());
}
