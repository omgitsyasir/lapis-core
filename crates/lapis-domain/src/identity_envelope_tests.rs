use super::*;

const FIXTURE: &str = include_str!("../../../protocol/v1/fixtures/identity/envelope.json");

fn user() -> UserId {
    UserId::parse("hh3rhufgiqst6bcssqq3t5i3tmejphiiffmvtrhttehomf7vcopq").unwrap()
}

#[test]
fn the_signing_bytes_are_prefix_kind_nul_payload() {
    assert_eq!(
        signing_bytes("deviceList", b"{}"),
        b"lapis-doc-v1\0deviceList\0{}".to_vec()
    );
}

#[test]
fn an_envelope_over_34_kib_is_refused() {
    let big = SignedEnvelope::new("deviceList", user(), &vec![b'a'; 25_000], &[0u8; 64]);
    assert!(big.check_size().is_ok());
    let huge = SignedEnvelope::new("deviceList", user(), &vec![b'a'; 26_200], &[0u8; 64]);
    assert!(matches!(
        huge.check_size(),
        Err(IdentityFormatError::TooLarge { .. })
    ));
    assert!(huge.check().is_err());
}

#[test]
fn the_fixture_envelope_round_trips_and_matches_its_signing_bytes() {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let envelope: SignedEnvelope = serde_json::from_value(fixture["envelope"].clone()).unwrap();
    envelope.check().unwrap();
    assert_eq!(envelope.kind, KIND_DEVICE_CERTIFICATE);
    assert_eq!(
        envelope.payload_bytes().unwrap(),
        fixture["payloadJson"].as_str().unwrap().as_bytes()
    );
    let signing: String = envelope
        .bytes_to_verify()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(signing, fixture["signingBytesHex"].as_str().unwrap());
    let signature: String = envelope
        .signature()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(signature, fixture["signatureHex"].as_str().unwrap());
    let again = serde_json::to_value(&envelope).unwrap();
    assert_eq!(again, fixture["envelope"]);
}

#[test]
fn a_malformed_envelope_is_refused() {
    let mut env = SignedEnvelope::new("deviceList", user(), b"{}", &[0u8; 64]);
    env.check().unwrap();
    env.sig = "AAAA".into();
    assert!(env.check().is_err());
    env.sig = base64url_encode(&[0u8; 64]);
    env.payload = "not base64!".into();
    assert!(env.check().is_err());
    env.payload = String::new();
    env.kind = "bad kind".into();
    assert!(env.check().is_err());
}
