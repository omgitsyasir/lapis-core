use super::*;
use crate::base64url_encode;

const NOW: i64 = 1_800_000_000_000;

fn user(n: u8) -> UserId {
    UserId::from_public_key(&[n; 32])
}

fn envelope(kind: &str, signer: u8, payload: &[u8]) -> SignedEnvelope {
    SignedEnvelope::new(kind, user(signer), payload, &[1; 64])
}

fn token(issuer: u8, holder: u8) -> SignedEnvelope {
    let token = FriendTokenPayload {
        issuer: user(issuer),
        holder: user(holder),
        token_id: "0c".repeat(16),
        issued_at_ms: NOW,
    };
    envelope(KIND_FRIEND_TOKEN, issuer, &token.to_payload().unwrap())
}

fn certificate(signer: u8) -> SignedEnvelope {
    let certificate = DeviceCertificate {
        user_id: user(signer),
        device_id: "a".to_owned(),
        transport_ids: vec![transport("t1")],
        issued_at_ms: NOW,
        serial: "0123456789abcdef".to_owned(),
    };
    let payload = certificate.to_payload().unwrap();
    envelope(KIND_DEVICE_CERTIFICATE, signer, &payload)
}

fn transport(id: &str) -> TransportId {
    TransportId {
        kind: "server".to_owned(),
        id: id.to_owned(),
    }
}

fn hello() -> HelloPayload {
    HelloPayload {
        issued_at_ms: NOW,
        to: user(2),
        public_key: base64url_encode(&[1; 32]),
        certificate: certificate(1),
        token: token(1, 2),
        invite_secret: Some(base64url_encode(&[9; 32])),
        wants_reply: true,
    }
}

#[test]
fn a_hello_round_trips_and_hides_its_secret() {
    let sent = hello();
    let bytes = sent.to_payload().unwrap();
    assert_eq!(HelloPayload::from_payload(&bytes).unwrap(), sent);
    let secret = sent.invite_secret.clone().unwrap();
    assert!(!format!("{sent:?}").contains(&secret));
    assert_eq!(sent.check_signer(&user(1)).unwrap().holder, user(2));
}

#[test]
fn a_hello_payload_over_the_signed_limit_is_refused() {
    let mut big = hello();
    big.token = envelope(KIND_FRIEND_TOKEN, 1, &vec![b' '; 16 * 1024]);
    big.to_payload().unwrap();
    big.certificate = envelope(KIND_DEVICE_CERTIFICATE, 1, &vec![b' '; 4 * 1024]);
    assert!(matches!(
        big.to_payload(),
        Err(DocumentFormatError::TooLarge { .. })
    ));
    let bytes = serde_json::to_vec(&big).unwrap();
    assert!(matches!(
        HelloPayload::from_payload(&bytes),
        Err(DocumentFormatError::TooLarge { .. })
    ));
}

#[test]
fn a_hello_with_a_wrong_member_is_refused() {
    type Break = fn(&mut HelloPayload);
    let cases: [(&str, Break); 4] = [
        ("/publicKey", |h| h.public_key = "AAAA".into()),
        ("/certificate", |h| h.certificate.kind = "profile".into()),
        ("/token", |h| h.token.kind = "deviceList".into()),
        ("/inviteSecret", |h| h.invite_secret = Some("AAAA".into())),
    ];
    for (path, break_it) in cases {
        let mut bad = hello();
        break_it(&mut bad);
        assert_eq!(bad.check(), Err(DocumentFormatError::at(path)), "{path}");
    }
}

#[test]
fn a_hello_token_must_be_from_its_signer_to_its_receiver() {
    assert!(hello().check_signer(&user(3)).is_err());
    for wrong in [token(1, 3), token(3, 2)] {
        let mut bad = hello();
        bad.token = wrong;
        assert_eq!(
            bad.check_signer(&user(1)),
            Err(DocumentFormatError::at("/token"))
        );
    }
}

#[test]
fn a_hello_certificate_is_the_signers_and_names_a_direct_transport() {
    let sent = hello();
    sent.check_transport(&transport("t1")).unwrap();
    assert_eq!(
        sent.check_transport(&transport("t2")),
        Err(DocumentFormatError::at("/certificate"))
    );
    let mut foreign = hello();
    foreign.certificate = certificate(3);
    assert_eq!(
        foreign.check_signer(&user(1)),
        Err(DocumentFormatError::at("/certificate"))
    );
}

#[test]
fn a_hello_from_the_future_or_over_7_days_old_is_refused() {
    let sent = hello();
    sent.check_time(NOW - FUTURE_SKEW_MS).unwrap();
    sent.check_time(NOW + HELLO_MAX_AGE_MS).unwrap();
    for now in [NOW - FUTURE_SKEW_MS - 1, NOW + HELLO_MAX_AGE_MS + 1] {
        assert_eq!(
            sent.check_time(now),
            Err(DocumentFormatError::at("/issuedAtMs"))
        );
    }
}

#[test]
fn a_friend_remove_round_trips_and_is_not_from_the_future() {
    let remove = FriendRemovePayload {
        issued_at_ms: NOW,
        to: user(2),
    };
    let bytes = remove.to_payload().unwrap();
    assert_eq!(FriendRemovePayload::from_payload(&bytes).unwrap(), remove);
    remove.check(NOW).unwrap();
    assert!(remove.check(NOW - FUTURE_SKEW_MS - 1).is_err());
}
