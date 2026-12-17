//! The signed document fixtures of `protocol/v1/fixtures/identity/documents/`: every signature
//! verifies with the published public key, and the files are what the domain formats write.
//! `regenerate_fixtures` rewrites them (Ed25519 is deterministic, so a rerun changes nothing).

use lapis_domain::{KeyRotationPayload, SignedEnvelope, base64url_encode};

use super::fixtures_build::{FILES, TEST_2, key, read, the_fixtures, write};
use crate::user_identity::keys::verify_envelope;
use crate::user_identity::test_support::unhex;

#[test]
#[ignore = "writes the fixture files"]
fn regenerate_fixtures() {
    let user = key(TEST_2);
    for (name, value) in the_fixtures(&user) {
        write(name, &value);
    }
}

#[test]
fn every_fixture_is_what_the_code_writes_and_every_signature_verifies() {
    let user = key(TEST_2);
    let expected = the_fixtures(&user);
    assert_eq!(expected.len(), FILES.len());
    for (name, value) in expected {
        assert_eq!(read(name), value, "{name}.json is out of date");
    }
}

#[test]
fn every_signature_verifies_with_the_published_public_key() {
    for name in &FILES[..6] {
        let fixture = read(name);
        let public: [u8; 32] = unhex(fixture["publicKeyHex"].as_str().unwrap())
            .try_into()
            .unwrap();
        let envelope: SignedEnvelope = serde_json::from_value(fixture["envelope"].clone()).unwrap();
        let payload = verify_envelope(&envelope, &public).unwrap();
        let expected = match fixture.get("payloadHex") {
            Some(frame) => unhex(frame.as_str().unwrap()),
            None => fixture["payloadJson"].as_str().unwrap().as_bytes().to_vec(),
        };
        assert_eq!(payload, expected, "{name}");
        // A changed payload does not verify.
        let mut other = envelope.clone();
        other.payload = base64url_encode(b"{}");
        assert!(verify_envelope(&other, &public).is_err());
        assert_eq!(
            fixture["envelopeBytes"].as_u64().unwrap() as usize,
            serde_json::to_vec(&envelope).unwrap().len()
        );
    }
}

#[test]
fn the_rotation_is_signed_by_both_keys() {
    let fixture = read("key-rotation");
    let new_public: [u8; 32] = unhex(fixture["newPublicKeyHex"].as_str().unwrap())
        .try_into()
        .unwrap();
    let outer: SignedEnvelope = serde_json::from_value(fixture["envelope"].clone()).unwrap();
    let rotation = KeyRotationPayload::from_payload(&outer.payload_bytes().unwrap()).unwrap();
    let accepted = verify_envelope(&rotation.accept, &new_public).unwrap();
    assert_eq!(
        accepted,
        fixture["acceptPayloadJson"].as_str().unwrap().as_bytes()
    );
    assert_eq!(rotation.new_key().unwrap(), new_public);
    assert_eq!(rotation.accepted().unwrap().old_user_id, outer.user_id);
    // The old key's signature does not stand in for the new key's.
    let old_public: [u8; 32] = unhex(fixture["publicKeyHex"].as_str().unwrap())
        .try_into()
        .unwrap();
    assert!(verify_envelope(&rotation.accept, &old_public).is_err());
}
