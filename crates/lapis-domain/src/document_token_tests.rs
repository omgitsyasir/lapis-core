use super::*;
use crate::MAX_DOCUMENT_PAYLOAD_BYTES;

fn user(n: u8) -> UserId {
    UserId::from_public_key(&[n; 32])
}

fn token_envelope() -> SignedEnvelope {
    let token = FriendTokenPayload {
        issuer: user(1),
        holder: user(2),
        token_id: "0f".repeat(16),
        issued_at_ms: 5,
    };
    SignedEnvelope::new(
        KIND_FRIEND_TOKEN,
        user(1),
        &token.to_payload().unwrap(),
        &[1; 64],
    )
}

#[test]
fn a_friend_token_has_a_32_character_id() {
    let mut token = FriendTokenPayload {
        issuer: user(1),
        holder: user(2),
        token_id: "0f".repeat(16),
        issued_at_ms: 5,
    };
    token.check().unwrap();
    let bytes = token.to_payload().unwrap();
    assert_eq!(FriendTokenPayload::from_payload(&bytes).unwrap(), token);
    assert!(String::from_utf8(bytes).unwrap().contains("tokenId"));
    for bad in [
        "0f".repeat(15) + "0",
        "0F".repeat(16),
        "0f".repeat(17),
        String::new(),
    ] {
        token.token_id = bad.clone();
        assert_eq!(
            token.check(),
            Err(DocumentFormatError::at("/tokenId")),
            "{bad}"
        );
    }
    token.token_id = "0f".repeat(16);
    token.holder = token.issuer.clone();
    assert!(token.check().is_err());
}

fn ids(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("{i:032x}")).collect()
}

#[test]
fn revoked_tokens_are_500_unique_ids_at_most() {
    let doc = |ids: Vec<String>| RevokedTokensPayload {
        version: Hlc::new(9, 0).to_string(),
        issued_at_ms: 9,
        ids,
    };
    let ok = doc(ids(500));
    ok.check().unwrap();
    assert!(ok.revokes(&format!("{:032x}", 499)));
    assert!(!ok.revokes(&format!("{:032x}", 500)));
    assert_eq!(doc(ids(501)).check(), Err(DocumentFormatError::at("/ids")));
    let mut dup = ids(3);
    dup.push(dup[1].clone());
    assert_eq!(doc(dup).check(), Err(DocumentFormatError::at("/ids/3")));
    assert_eq!(
        doc(vec!["short".into()]).check(),
        Err(DocumentFormatError::at("/ids/0"))
    );
    let bytes = ok.to_payload().unwrap();
    assert_eq!(RevokedTokensPayload::from_payload(&bytes).unwrap(), ok);
    // 500 ids stay inside a document payload.
    assert!(bytes.len() <= MAX_DOCUMENT_PAYLOAD_BYTES);
}

#[test]
fn a_relay_request_asks_only_for_profile_stats_and_presence() {
    let request = |kinds: &[&str]| RelayRequestPayload {
        version: Hlc::new(9, 0).to_string(),
        issued_at_ms: 9,
        about: user(1),
        token: token_envelope(),
        kinds: kinds.iter().map(|k| (*k).to_owned()).collect(),
    };
    request(&["profile", "stats", "presence"]).check().unwrap();
    request(&["stats"]).check().unwrap();
    for bad in [
        vec!["avatar"],
        vec!["profile", "keyRotation"],
        vec![],
        vec!["profile", "profile"],
        vec!["profile", "stats", "presence", "profile"],
    ] {
        assert_eq!(
            request(&bad).check(),
            Err(DocumentFormatError::at("/kinds")),
            "{bad:?}"
        );
    }
    let mut wrong = request(&["stats"]);
    wrong.token.kind = "deviceList".into();
    assert_eq!(wrong.check(), Err(DocumentFormatError::at("/token")));
    let good = request(&["profile"]);
    let bytes = good.to_payload().unwrap();
    assert_eq!(RelayRequestPayload::from_payload(&bytes).unwrap(), good);
}

#[test]
fn a_last_seen_hint_has_its_kind_and_a_time() {
    let hint = LastSeenHint::new(user(3), 1234);
    hint.check().unwrap();
    let json = serde_json::to_value(&hint).unwrap();
    assert_eq!(json["kind"], "lastSeen");
    assert_eq!(json["lastSeenMs"], 1234);
    let mut other = hint.clone();
    other.kind = "profile".into();
    assert_eq!(other.check(), Err(DocumentFormatError::at("/kind")));
    let mut negative = hint;
    negative.last_seen_ms = -1;
    assert_eq!(
        negative.check(),
        Err(DocumentFormatError::at("/lastSeenMs"))
    );
}
