use lapis_domain::{SignedEnvelope, UserId};
use lapis_extensions::MemorySecretStore;
use serde_json::Value;

use super::codes::IdentityError;
use super::keys::*;
use crate::user_identity::test_support::{hex, unhex};
use lapis_extensions::SecretStore;

const FIXTURE: &str = include_str!("../../../../protocol/v1/fixtures/identity/envelope.json");

fn key(byte: u8) -> UserKey {
    UserKey::from_secret(&[byte; 32])
}

#[test]
fn the_published_envelope_verifies_and_a_changed_one_does_not() {
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    let public: [u8; 32] = unhex(fixture["publicKeyHex"].as_str().unwrap())
        .try_into()
        .unwrap();
    let envelope: SignedEnvelope = serde_json::from_value(fixture["envelope"].clone()).unwrap();
    let payload = verify_envelope(&envelope, &public).unwrap();
    assert_eq!(payload, fixture["payloadJson"].as_str().unwrap().as_bytes());

    let mut changed = envelope.clone();
    changed.kind = "deviceRevocation".into();
    assert!(matches!(
        verify_envelope(&changed, &public),
        Err(IdentityError::BadSignature)
    ));
    let mut other_payload = envelope;
    other_payload.payload = lapis_domain::base64url_encode(b"{}");
    assert!(verify_envelope(&other_payload, &public).is_err());
}

#[test]
fn the_fixture_secret_key_makes_the_fixture_user_id() {
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    let secret: [u8; 32] = unhex(fixture["secretKeyHex"].as_str().unwrap())
        .try_into()
        .unwrap();
    let key = UserKey::from_secret(&secret);
    assert_eq!(
        hex(&key.public()),
        fixture["publicKeyHex"].as_str().unwrap()
    );
    let envelope: SignedEnvelope = serde_json::from_value(fixture["envelope"].clone()).unwrap();
    assert_eq!(key.user_id(), envelope.user_id);
    // Ed25519 is deterministic: signing the same bytes gives the published signature.
    let payload = envelope.payload_bytes().unwrap();
    let signed = key.sign_envelope("deviceCertificate", &payload).unwrap();
    assert_eq!(signed, envelope);
}

#[test]
fn a_signature_by_another_key_or_for_another_user_is_refused() {
    let (mine, other) = (key(1), key(2));
    let envelope = mine.sign_envelope("deviceCertificate", b"{}").unwrap();
    assert!(verify_envelope(&envelope, &mine.public()).is_ok());
    assert!(verify_envelope(&envelope, &other.public()).is_err());
    let mut claimed = other.sign_envelope("deviceCertificate", b"{}").unwrap();
    claimed.user_id = mine.user_id();
    assert!(verify_envelope(&claimed, &mine.public()).is_err());
    let mut weak_sig = envelope;
    weak_sig.sig = lapis_domain::base64url_encode(&[0u8; 64]);
    assert!(verify_envelope(&weak_sig, &mine.public()).is_err());
}

#[test]
fn an_envelope_over_the_limit_is_refused_when_signing() {
    let big = vec![b'a'; 40 * 1024];
    assert!(key(1).sign_envelope("deviceList", &big).is_err());
}

#[test]
fn debug_shows_the_user_id_and_never_the_secret() {
    let key = key(7);
    let text = format!("{key:?}");
    assert!(text.contains(key.user_id().as_str()));
    assert!(!text.contains(&hex(&*key.secret())));
}

#[test]
fn the_key_round_trips_through_the_keychain() {
    let secrets = MemorySecretStore::default();
    assert!(load_user_key(&secrets).unwrap().is_none());
    let key = key(9);
    store_user_key(&secrets, &key).unwrap();
    let loaded = load_user_key(&secrets).unwrap().unwrap();
    assert_eq!(loaded.public(), key.public());
    delete_user_key(&secrets).unwrap();
    assert!(load_user_key(&secrets).unwrap().is_none());
}

#[test]
fn a_damaged_entry_reads_as_none_and_an_unavailable_keychain_as_an_error() {
    let secrets = MemorySecretStore::default();
    secrets.set(SERVICE, USER_KEY_ACCOUNT, "not a key").unwrap();
    assert!(load_user_key(&secrets).unwrap().is_none());
    secrets.set_unavailable(true);
    assert!(matches!(
        load_user_key(&secrets),
        Err(IdentityError::Keychain(_))
    ));
    assert!(matches!(
        store_user_key(&secrets, &key(1)),
        Err(IdentityError::Keychain(_))
    ));
}

#[test]
fn serials_are_16_hex_digits_and_random() {
    let (a, b) = (new_serial().unwrap(), new_serial().unwrap());
    assert!(lapis_domain::is_serial(&a));
    assert_ne!(a, b);
    let user = UserId::from_public_key(&key(1).public());
    assert_eq!(user.as_str().len(), 52);
}
