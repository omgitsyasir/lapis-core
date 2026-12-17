use super::*;

fn payload(pairing: &str) -> InvitePayload {
    InvitePayload {
        v: 1,
        user_id: UserId::from_public_key(&[3; 32]),
        secret: base64url_encode(&[9; 32]),
        expires_at_ms: 1000,
        pairing: pairing.to_owned(),
    }
}

fn record(state: InviteState, wall: u64) -> InviteRecordPayload {
    InviteRecordPayload {
        version: Hlc::new(wall, 0).to_string(),
        invite_id: "ab".repeat(16),
        secret_hash: invite_secret_hash(&base64url_encode(&[9; 32])).unwrap(),
        created_at_ms: 1,
        expires_at_ms: 1000,
        state,
    }
}

#[test]
fn invite_text_round_trips_and_the_raw_payload_is_read_too() {
    let invite = payload("pair-me");
    let text = invite.to_text().unwrap();
    assert!(text.starts_with("lapis://friend?v=1&i="));
    assert_eq!(InvitePayload::parse(&text).unwrap(), invite);
    assert_eq!(InvitePayload::parse(&format!(" {text}\n")).unwrap(), invite);
    let json = invite.to_json().unwrap();
    assert!(json.contains("\"expiresAtMs\":1000") && json.contains("\"userId\""));
    assert_eq!(InvitePayload::parse(&json).unwrap(), invite);
    for bad in [
        "",
        "lapis://friend?v=1&i=***",
        "lapis://friend?v=2&i=e30",
        "{}",
    ] {
        assert!(InvitePayload::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn invite_ttl_59_and_604801_are_refused_at_ttl_seconds() {
    for bad in [0, 59, 604_801] {
        assert_eq!(
            check_invite_ttl(bad),
            Err(DocumentFormatError::at("/ttlSeconds")),
            "{bad}"
        );
    }
    check_invite_ttl(60).unwrap();
    check_invite_ttl(604_800).unwrap();
}

#[test]
fn invite_pairing_over_2048_bytes_and_text_over_4096_are_refused() {
    payload(&"p".repeat(MAX_PAIRING_BYTES)).to_text().unwrap();
    let long = payload(&"p".repeat(MAX_PAIRING_BYTES + 1));
    assert_eq!(long.to_text(), Err(DocumentFormatError::at("/pairing")));
    let input = "x".repeat(MAX_INVITE_TEXT_BYTES + 1);
    assert!(matches!(
        InvitePayload::parse(&input),
        Err(DocumentFormatError::TooLarge { .. })
    ));
    // Escaping can push a pairing within its limit over the text's.
    let escaped = payload(&"\"".repeat(MAX_PAIRING_BYTES));
    assert!(matches!(
        escaped.to_text(),
        Err(DocumentFormatError::TooLarge { .. })
    ));
}

#[test]
fn invite_debug_hides_the_secret_and_the_pairing() {
    let invite = payload("very-private-pairing");
    let shown = format!("{invite:?}");
    assert!(!shown.contains("very-private-pairing"));
    assert!(!shown.contains(&invite.secret));
}

#[test]
fn an_invite_record_keeps_only_the_hash_of_the_secret() {
    let secret = base64url_encode(&[9; 32]);
    let open = record(InviteState::Open, 1);
    open.check().unwrap();
    let bytes = open.to_payload().unwrap();
    assert!(!String::from_utf8(bytes.clone()).unwrap().contains(&secret));
    assert_eq!(InviteRecordPayload::from_payload(&bytes).unwrap(), open);
    assert!(open.matches_secret(&secret));
    assert!(!open.matches_secret(&base64url_encode(&[8; 32])));
    assert!(!open.matches_secret("short"));
    assert!(open.is_open(999));
    assert!(!open.is_open(1000));
    assert!(!record(InviteState::Used, 1).is_open(1));
}

#[test]
fn a_terminal_invite_version_beats_a_newer_open_one() {
    let used = record(InviteState::Used, 1);
    let open = record(InviteState::Open, 9);
    assert_eq!(effective_invite([&used, &open]), Some(&used));
    assert_eq!(effective_invite([&open, &used]), Some(&used));
    let older = record(InviteState::Open, 2);
    assert_eq!(effective_invite([&open, &older]), Some(&open));
    let cancelled = record(InviteState::Cancelled, 3);
    assert_eq!(effective_invite([&used, &cancelled]), Some(&cancelled));
    assert_eq!(effective_invite([]), None);
}
