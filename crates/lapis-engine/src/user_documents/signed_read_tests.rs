//! `newest_verifying`: the newest op the verifier accepts, never a tombstone.

use lapis_domain::{KIND_PROFILE, OpChange, OpKind};
use serde_json::json;

use super::signed_read::newest_verifying;
use crate::user_identity::keys::{UserKey, load_user_key};
use crate::user_identity::test_support::Dev;

#[tokio::test]
async fn the_newest_accepted_version_wins_and_the_rest_are_passed_over() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    let key = load_user_key(&*dev.engine.shared().identity.secrets)
        .unwrap()
        .unwrap();
    let entity = key.user_id().to_string();
    let store = &dev.engine.shared().store;
    let write = |value| {
        store
            .write_identity_op(OpKind::Profile, &entity, OpChange::Set(value))
            .unwrap();
    };
    let signed = |payload: &str| -> serde_json::Value {
        serde_json::to_value(key.sign_envelope(KIND_PROFILE, payload.as_bytes()).unwrap()).unwrap()
    };
    write(signed("one"));
    write(signed("two"));
    write(signed("bad"));
    write(json!({"junk": 1}));
    let stranger = UserKey::generate().unwrap();
    write(serde_json::to_value(stranger.sign_envelope(KIND_PROFILE, b"two").unwrap()).unwrap());

    let owner = key.user_id();
    let accept = |text: &'static str| {
        let owner = owner.clone();
        move |envelope: &lapis_domain::SignedEnvelope| {
            let ours = envelope.user_id == owner;
            let said = envelope.payload_bytes().ok()?;
            (ours && said == text.as_bytes()).then(|| String::from_utf8_lossy(&said).into_owned())
        }
    };
    let (found, row) = newest_verifying(store, OpKind::Profile, &entity, accept("two"))
        .unwrap()
        .unwrap();
    assert_eq!(found, "two");
    let all = store
        .identity_op_versions(OpKind::Profile, &entity)
        .unwrap();
    assert!(row.hlc < all.last().unwrap().hlc);
    let (found, _) = newest_verifying(store, OpKind::Profile, &entity, accept("one"))
        .unwrap()
        .unwrap();
    assert_eq!(found, "one");
    assert!(
        newest_verifying(store, OpKind::Profile, &entity, accept("three"))
            .unwrap()
            .is_none()
    );
    // A tombstone is refused at the store, so no reader has one to pass over.
    let refused = store.write_identity_op(OpKind::Profile, &entity, OpChange::Tombstone);
    assert!(refused.is_err());
}
