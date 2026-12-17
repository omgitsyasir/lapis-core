use super::*;
use crate::{SignedEnvelope, base64url_encode};

const OLD_KEY: [u8; 32] = [1; 32];
const NEW_KEY: [u8; 32] = [2; 32];
const AT: i64 = 1_700_000_000_000;

fn accept_envelope(old: &UserId, new: &UserId, user: &UserId, at: i64) -> SignedEnvelope {
    let record = RotationAccept {
        old_user_id: old.clone(),
        new_user_id: new.clone(),
        at_ms: at,
    };
    let bytes = serde_json::to_vec(&record).unwrap();
    SignedEnvelope::new(KIND_KEY_ROTATION_ACCEPT, user.clone(), &bytes, &[9; 64])
}

fn rotation() -> KeyRotationPayload {
    let old = UserId::from_public_key(&OLD_KEY);
    let new = UserId::from_public_key(&NEW_KEY);
    KeyRotationPayload {
        version: Hlc::new(AT as u64, 0).to_string(),
        issued_at_ms: AT,
        accept: accept_envelope(&old, &new, &new, AT),
        old_user_id: old,
        new_user_id: new,
        new_public_key: base64url_encode(&NEW_KEY),
        at_ms: AT,
    }
}

fn paths(rotation: &KeyRotationPayload) -> Vec<String> {
    match rotation.check() {
        Err(DocumentFormatError::Invalid { paths }) => paths,
        other => panic!("expected invalid, got {other:?}"),
    }
}

#[test]
fn a_good_rotation_checks_and_round_trips() {
    let r = rotation();
    r.check().unwrap();
    assert_eq!(r.new_key().unwrap(), NEW_KEY);
    assert_eq!(r.accepted().unwrap().at_ms, AT);
    let bytes = r.to_payload().unwrap();
    assert_eq!(KeyRotationPayload::from_payload(&bytes).unwrap(), r);
    assert!(
        String::from_utf8(bytes)
            .unwrap()
            .contains("keyRotationAccept")
    );
}

#[test]
fn a_new_user_id_that_is_not_the_hash_of_the_key_is_refused() {
    let mut r = rotation();
    r.new_user_id = UserId::from_public_key(&[5; 32]);
    r.accept = accept_envelope(&r.old_user_id, &r.new_user_id, &r.new_user_id, AT);
    assert_eq!(paths(&r), ["/newUserId"]);
    let mut short = rotation();
    short.new_public_key = base64url_encode(&NEW_KEY[..31]);
    assert_eq!(paths(&short), ["/newPublicKey"]);
    let mut junk = rotation();
    junk.new_public_key = "!!".into();
    assert_eq!(paths(&junk), ["/newPublicKey"]);
}

#[test]
fn old_equal_to_new_is_refused() {
    let mut r = rotation();
    r.new_user_id = r.old_user_id.clone();
    r.new_public_key = base64url_encode(&OLD_KEY);
    r.accept = accept_envelope(&r.old_user_id, &r.new_user_id, &r.new_user_id, AT);
    assert_eq!(paths(&r), ["/newUserId"]);
}

#[test]
fn an_accept_that_names_another_user_or_record_is_refused() {
    let other = UserId::from_public_key(&[8; 32]);
    let mut by_other = rotation();
    by_other.accept = accept_envelope(&by_other.old_user_id, &by_other.new_user_id, &other, AT);
    assert_eq!(paths(&by_other), ["/accept"]);
    let mut other_new = rotation();
    other_new.accept = accept_envelope(&other_new.old_user_id, &other, &other_new.new_user_id, AT);
    assert_eq!(paths(&other_new), ["/accept"]);
    let mut other_time = rotation();
    other_time.accept = accept_envelope(
        &other_time.old_user_id,
        &other_time.new_user_id,
        &other_time.new_user_id,
        AT + 1,
    );
    assert_eq!(paths(&other_time), ["/accept"]);
    let mut wrong_kind = rotation();
    wrong_kind.accept.kind = "deviceList".into();
    assert_eq!(paths(&wrong_kind), ["/accept"]);
    let mut junk = rotation();
    junk.accept.payload = base64url_encode(b"{}");
    assert_eq!(paths(&junk), ["/accept"]);
    let mut bad_version = rotation();
    bad_version.version = "1".into();
    assert_eq!(paths(&bad_version), ["/version"]);
}
