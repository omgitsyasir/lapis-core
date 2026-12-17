//! Ops that do not verify never hide the ones that do: the bad op is written AFTER the good
//! one, with a newer clock (`protocol/v1/lapis-identity.md` §5).

use lapis_domain::{OpChange, OpKind, certificate_entity, revocation_entity};
use serde_json::json;

use super::keys::{load_user_key, new_serial};
use super::test_support::Dev;
use super::view::IdentityView;
use crate::IdentityState;
use crate::user_identity::api::set_op;

async fn rig() -> (Dev, super::keys::UserKey) {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    let key = load_user_key(&*dev.engine.shared().identity.secrets)
        .unwrap()
        .unwrap();
    (dev, key)
}

fn view(dev: &Dev) -> IdentityView {
    let inner = dev.engine.shared();
    IdentityView::load(&inner.store, &*dev.engine.shared().identity.secrets)
        .unwrap()
        .unwrap()
}

fn junk(dev: &Dev, kind: OpKind, entity: &str) {
    let change = OpChange::Set(json!({"v": 1, "payload": "!", "sig": "!"}));
    let store = &dev.engine.shared().store;
    store.write_identity_op(kind, entity, change).unwrap();
}

#[tokio::test]
async fn a_newer_unsigned_revocation_op_does_not_bring_a_revoked_device_back() {
    let (dev, key) = rig().await;
    let serial = new_serial().unwrap();
    let certificate = key.certify("dev-b", Vec::new(), &serial, 10).unwrap();
    let store = dev.engine.shared().store.clone();
    let entity = certificate_entity(&key.user_id(), "dev-b");
    let op = set_op(&certificate).unwrap();
    store
        .write_identity_op(OpKind::DeviceCertificate, &entity, op)
        .unwrap();
    let revoked = revocation_entity(&key.user_id(), &serial);
    let envelope = key.revoke("dev-b", &serial, 5).unwrap();
    let op = set_op(&envelope).unwrap();
    store
        .write_identity_op(OpKind::DeviceRevocation, &revoked, op)
        .unwrap();
    assert!(view(&dev).is_revoked("dev-b"));

    junk(&dev, OpKind::DeviceRevocation, &revoked);
    // A tombstone cannot be written at all.
    assert!(
        store
            .write_identity_op(OpKind::DeviceRevocation, &revoked, OpChange::Tombstone)
            .is_err()
    );
    let after = view(&dev);
    assert!(after.is_revoked("dev-b"));
    assert!(after.live_certificate("dev-b").is_none());
    assert!(after.skipped >= 1);
}

#[tokio::test]
async fn a_newer_garbled_certificate_does_not_hide_the_valid_one() {
    let (dev, key) = rig().await;
    let entity = certificate_entity(&key.user_id(), &dev.id);
    assert!(view(&dev).live_certificate(&dev.id).is_some());
    junk(&dev, OpKind::DeviceCertificate, &entity);
    let after = view(&dev);
    assert!(after.live_certificate(&dev.id).is_some());
    assert!(after.skipped >= 1);
    assert!(matches!(
        dev.engine.identity().await.unwrap(),
        IdentityState::Ready { .. }
    ));
}

#[tokio::test]
async fn a_newer_garbled_user_key_op_does_not_make_the_identity_none() {
    let (dev, key) = rig().await;
    junk(&dev, OpKind::UserKey, key.user_id().as_str());
    junk(&dev, OpKind::UserKey, "someone-else");
    let after = view(&dev);
    assert_eq!(after.user_id, key.user_id());
    assert!(after.skipped >= 2);
    assert!(matches!(
        dev.engine.identity().await.unwrap(),
        IdentityState::Ready { .. }
    ));
}
