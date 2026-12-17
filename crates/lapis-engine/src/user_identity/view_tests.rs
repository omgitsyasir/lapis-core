use std::sync::Arc;

use lapis_domain::{
    DeviceList, Hlc, OpKind, SignedEnvelope, base64url_encode, certificate_entity,
    revocation_entity,
};

use super::keys::UserKey;
use super::view::IdentityView;
use crate::engine::Inner;
use crate::user_identity::api::set_op;
use crate::user_identity::keys::{load_user_key, new_serial};
use crate::user_identity::test_support::Dev;

struct Rig {
    dev: Dev,
    inner: Arc<Inner>,
    key: UserKey,
}

impl Rig {
    async fn new() -> Self {
        let dev = Dev::new().await;
        dev.engine.create_identity().await.unwrap();
        let inner = dev.engine.shared();
        let key = load_user_key(&*inner.identity.secrets).unwrap().unwrap();
        Self { dev, inner, key }
    }

    fn view(&self) -> IdentityView {
        IdentityView::load(&self.inner.store, &*self.inner.identity.secrets)
            .unwrap()
            .unwrap()
    }

    fn write(&self, kind: OpKind, entity: String, envelope: &SignedEnvelope) {
        let change = set_op(envelope).unwrap();
        self.inner
            .store
            .write_identity_op(kind, &entity, change)
            .unwrap();
    }

    /// A certificate of `device` signed by `key`.
    fn certify(&self, key: &UserKey, device: &str, serial: &str, at: i64) -> SignedEnvelope {
        let mut envelope = key.certify(device, Vec::new(), serial, at).unwrap();
        envelope.user_id = self.key.user_id();
        envelope
    }

    fn issue(&self, device: &str, serial: &str, at: i64) {
        let envelope = self.certify(&self.key, device, serial, at);
        let entity = certificate_entity(&self.key.user_id(), device);
        self.write(OpKind::DeviceCertificate, entity, &envelope);
    }

    fn revoke(&self, device: &str, serial: &str) -> SignedEnvelope {
        self.key.revoke(device, serial, 5).unwrap()
    }

    fn write_revocation(&self, serial: &str, envelope: &SignedEnvelope) {
        let entity = revocation_entity(&self.key.user_id(), serial);
        self.write(OpKind::DeviceRevocation, entity, envelope);
    }
}

#[tokio::test]
async fn a_certificate_signed_by_another_key_is_not_live() {
    let rig = Rig::new().await;
    let stranger = UserKey::from_secret(&[5; 32]);
    let forged = rig.certify(&stranger, "dev-b", &new_serial().unwrap(), 10);
    let entity = certificate_entity(&rig.key.user_id(), "dev-b");
    rig.write(OpKind::DeviceCertificate, entity, &forged);
    let view = rig.view();
    assert!(view.live_certificate("dev-b").is_none());
    assert_eq!(view.skipped, 1);
    // It is only skipped: this device is still ready.
    assert!(view.ready_key(&rig.dev.id).is_some());
}

#[tokio::test]
async fn a_revocation_with_a_bad_signature_changes_nothing_and_a_good_one_does() {
    let rig = Rig::new().await;
    let serial = new_serial().unwrap();
    rig.issue("dev-c", &serial, 10);
    assert!(rig.view().live_certificate("dev-c").is_some());

    let mut bad = rig.revoke("dev-c", &serial);
    bad.sig = base64url_encode(&[1u8; 64]);
    rig.write_revocation(&serial, &bad);
    let view = rig.view();
    assert!(view.live_certificate("dev-c").is_some());
    assert_eq!(view.skipped, 1);

    // A good one replaces the bad one for the same serial.
    rig.write_revocation(&serial, &rig.revoke("dev-c", &serial));
    let view = rig.view();
    assert!(view.live_certificate("dev-c").is_none());
    assert!(view.is_revoked("dev-c"));
    assert!(view.revoked.contains(&serial));
}

#[tokio::test]
async fn a_certificate_for_a_revoked_serial_is_not_live_and_a_new_serial_is() {
    let rig = Rig::new().await;
    let serial = new_serial().unwrap();
    rig.write_revocation(&serial, &rig.revoke("dev-d", &serial));
    rig.issue("dev-d", &serial, 10);
    assert!(rig.view().live_certificate("dev-d").is_none());

    // The device comes back with a new certificate.
    let fresh = new_serial().unwrap();
    rig.issue("dev-d", &fresh, 20);
    let view = rig.view();
    assert_eq!(
        view.live_certificate("dev-d").unwrap().certificate.serial,
        fresh
    );
    assert!(!view.is_revoked("dev-d"));
}

#[tokio::test]
async fn a_certificate_filed_under_another_entity_is_skipped() {
    let rig = Rig::new().await;
    let envelope = rig.certify(&rig.key, "dev-e", &new_serial().unwrap(), 10);
    let entity = certificate_entity(&rig.key.user_id(), "dev-other");
    rig.write(OpKind::DeviceCertificate, entity, &envelope);
    let view = rig.view();
    assert!(!view.certificates.contains_key("dev-e"));
    assert_eq!(view.skipped, 1);
}

#[tokio::test]
async fn the_signed_device_list_verifies_and_lists_the_live_devices() {
    let rig = Rig::new().await;
    let serial = new_serial().unwrap();
    rig.issue("dev-f", &serial, 10);
    rig.write_revocation(&serial, &rig.revoke("dev-f", &serial));
    let view = rig.view();
    let version: Hlc = rig.inner.store.newest_identity_hlc().unwrap().unwrap();
    let envelope = view
        .signed_device_list(&rig.key, version, 99, None)
        .unwrap();
    let payload = crate::user_identity::keys::verify_envelope(&envelope, &view.public_key).unwrap();
    let list: DeviceList = serde_json::from_slice(&payload).unwrap();
    assert_eq!(list.certificates.len(), 1);
    assert_eq!(list.revoked, vec![serial]);
    assert_eq!(list.version, version.to_string());
}
