use std::sync::Arc;

use lapis_domain::{
    DeviceList, Hlc, OpKind, SignedEnvelope, base64url_encode, certificate_entity,
    revocation_entity,
};

use super::keys::UserKey;
use super::view::IdentityView;
use crate::IdentityState;
use crate::engine::Inner;
use crate::user_identity::api::set_op;
use crate::user_identity::keys::{load_user_key, new_serial};
use crate::user_identity::test_support::{Dev, carry, exchange, pair};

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
        let key = load_user_key(&*dev.secrets).unwrap().unwrap();
        Self { dev, inner, key }
    }

    fn view(&self) -> IdentityView {
        IdentityView::load(&self.inner.store, &*self.dev.secrets)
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
async fn ops_without_the_key_are_not_ready() {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let b = Dev::new().await;
    carry(&a.engine, &b.engine).await;
    assert_eq!(b.engine.identity().await.unwrap(), IdentityState::None);
    let inner = b.engine.shared();
    let view = IdentityView::load(&inner.store, &*b.secrets)
        .unwrap()
        .unwrap();
    assert!(view.key.is_none());
    assert!(view.live_certificate(&a.id).is_some());
    // The ops only: nothing in the keychain.
    assert!(!b.has_key());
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

#[tokio::test]
async fn restoring_on_b_while_a_revokes_c_leaves_a_and_b_live_and_c_revoked_everywhere() {
    let (a, b) = pair().await;
    let c = Dev::new().await;
    let kit = a
        .engine
        .export_recovery_kit("correct horse battery staple".into())
        .await
        .unwrap();
    c.engine
        .restore_identity(kit.text, "correct horse battery staple".into())
        .await
        .unwrap();
    exchange(&a.engine, &c.engine).await;
    exchange(&a.engine, &b.engine).await;

    // A revokes C while D restores on yet another device; both reach everyone.
    let d = Dev::new().await;
    a.engine.revoke_device(&c.id).await.unwrap();
    let kit = b
        .engine
        .export_recovery_kit("correct horse battery staple".into())
        .await
        .unwrap();
    d.engine
        .restore_identity(kit.text, "correct horse battery staple".into())
        .await
        .unwrap();
    for _ in 0..2 {
        for (from, to) in [
            (&a, &b),
            (&b, &c),
            (&c, &d),
            (&d, &a),
            (&a, &d),
            (&b, &a),
            (&c, &a),
            (&d, &b),
        ] {
            carry(&from.engine, &to.engine).await;
        }
    }

    for dev in [&a, &b, &d] {
        let inner = dev.engine.shared();
        let view = IdentityView::load(&inner.store, &*dev.secrets)
            .unwrap()
            .unwrap();
        let live = view.live_devices();
        assert!(live.contains(&a.id) && live.contains(&b.id) && live.contains(&d.id));
        assert!(!live.contains(&c.id));
        assert!(view.is_revoked(&c.id));
        assert!(matches!(
            dev.engine.identity().await.unwrap(),
            IdentityState::Ready { .. }
        ));
    }
    // The revoked device is out, with its key gone.
    assert_eq!(c.engine.identity().await.unwrap(), IdentityState::None);
    assert!(!c.has_key());
}
