use lapis_domain::{
    DeviceCertificate, KIND_DEVICE_CERTIFICATE, MAX_CERTIFICATE_PAYLOAD_BYTES, TransportId,
    certificate_entity, merge_device_lists,
};

use super::api::{own_transport_ids, set_op};
use super::keys::{load_user_key, new_serial};
use super::transport::apply_transport_ids;
use super::view::IdentityView;
use crate::user_identity::test_support::Dev;
use lapis_domain::OpKind;

fn id(kind: &str, id: &str) -> TransportId {
    TransportId {
        kind: kind.into(),
        id: id.into(),
    }
}

/// Ids with which the certificate of `device_id` serializes to exactly `bytes`.
pub(super) fn ids_of_size(device_id: &str, bytes: usize) -> Vec<TransportId> {
    let user_id = lapis_domain::UserId::from_public_key(&[0; 32]);
    let size = |ids: &[TransportId]| {
        let certificate = DeviceCertificate {
            user_id: user_id.clone(),
            device_id: device_id.to_owned(),
            transport_ids: ids.to_vec(),
            issued_at_ms: 1_800_000_000_000,
            serial: "0".repeat(16),
        };
        certificate.to_payload().unwrap().len()
    };
    let mut ids = vec![id("server", &"a".repeat(128)), id("server", "b")];
    let spare = bytes - size(&ids);
    ids[1].id.push_str(&"b".repeat(spare));
    assert_eq!(size(&ids), bytes);
    ids
}

fn certificate(dev: &Dev) -> lapis_domain::DeviceCertificate {
    let inner = dev.engine.shared();
    let view = IdentityView::load(&inner.store, &*dev.engine.shared().identity.secrets)
        .unwrap()
        .unwrap();
    view.live_certificate(&dev.id).unwrap().certificate.clone()
}

fn op_count(dev: &Dev) -> usize {
    let inner = dev.engine.shared();
    let rows = inner.store.identity_ops(OpKind::DeviceCertificate).unwrap();
    rows.len()
        + inner
            .store
            .export_changes(&Default::default(), 2000)
            .unwrap()
            .ops
            .len()
}

#[tokio::test]
async fn a_changed_set_reissues_the_certificate_and_the_same_set_writes_nothing() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    let inner = dev.engine.shared();
    let first = certificate(&dev);
    assert!(first.transport_ids.is_empty());

    let ids = vec![
        id("providerb", "2"),
        id("providera", "1"),
        id("providera", "1"),
    ];
    assert!(apply_transport_ids(&inner, ids.clone()).await.unwrap());
    let second = certificate(&dev);
    assert_eq!(second.serial, first.serial);
    assert!(second.issued_at_ms > first.issued_at_ms);
    // Sorted, without the duplicate.
    assert_eq!(
        second.transport_ids,
        vec![id("providera", "1"), id("providerb", "2")]
    );

    let before = op_count(&dev);
    assert!(!apply_transport_ids(&inner, ids).await.unwrap());
    assert_eq!(op_count(&dev), before);
    assert_eq!(certificate(&dev), second);
}

#[tokio::test]
async fn ids_set_before_create_are_in_the_first_certificate() {
    let dev = Dev::new().await;
    let inner = dev.engine.shared();
    assert!(
        apply_transport_ids(&inner, vec![id("providera", "abc")])
            .await
            .unwrap()
    );
    // Not ready: the ids wait and no op was written.
    assert!(
        inner
            .store
            .identity_ops(OpKind::DeviceCertificate)
            .unwrap()
            .is_empty()
    );
    dev.engine.create_identity().await.unwrap();
    assert_eq!(
        certificate(&dev).transport_ids,
        vec![id("providera", "abc")]
    );
}

#[tokio::test]
async fn invalid_ids_are_refused_and_change_nothing() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    let inner = dev.engine.shared();
    let nine: Vec<TransportId> = (0..9).map(|n| id("providera", &n.to_string())).collect();
    let bad_kind = vec![id("Provider", "1")];
    let long = vec![id("providera", &"x".repeat(129))];
    for ids in [nine, bad_kind, long, vec![id("providera", "")]] {
        let error = apply_transport_ids(&inner, ids).await.unwrap_err();
        assert_eq!(error.code, "identity.invalidTransportIds");
    }
    assert!(certificate(&dev).transport_ids.is_empty());
}

#[tokio::test]
async fn transport_ids_over_certificate_cap_refused() {
    let dev = Dev::new().await;
    let inner = dev.engine.shared();
    let over = ids_of_size(&dev.id, MAX_CERTIFICATE_PAYLOAD_BYTES + 1);
    // Refused before there is a certificate, so that no identity is made with them.
    let error = apply_transport_ids(&inner, over.clone()).await.unwrap_err();
    assert_eq!(error.code, "identity.invalidTransportIds");
    assert!(own_transport_ids(&inner.store).unwrap().is_empty());

    dev.engine.create_identity().await.unwrap();
    let fits = ids_of_size(&dev.id, MAX_CERTIFICATE_PAYLOAD_BYTES);
    assert!(apply_transport_ids(&inner, fits.clone()).await.unwrap());
    let held = certificate(&dev);
    assert_eq!(held.transport_ids, fits);
    let error = apply_transport_ids(&inner, over).await.unwrap_err();
    assert_eq!(error.code, "identity.invalidTransportIds");
    assert_eq!(certificate(&dev), held);
    assert_eq!(own_transport_ids(&inner.store).unwrap(), fits);

    // A certificate already written over the cap, as beta.11 allowed, still reads and merges.
    let key = load_user_key(&*dev.engine.shared().identity.secrets)
        .unwrap()
        .unwrap();
    let big: Vec<TransportId> = (0..8)
        .map(|n| id("server", &n.to_string().repeat(128)))
        .collect();
    let old = DeviceCertificate {
        user_id: key.user_id(),
        device_id: "old-device".to_owned(),
        transport_ids: big.clone(),
        issued_at_ms: 1,
        serial: new_serial().unwrap(),
    };
    let payload = old.to_payload().unwrap();
    assert!(payload.len() > MAX_CERTIFICATE_PAYLOAD_BYTES);
    let envelope = key
        .sign_envelope(KIND_DEVICE_CERTIFICATE, &payload)
        .unwrap();
    let entity = certificate_entity(&key.user_id(), "old-device");
    inner
        .store
        .write_identity_op(
            OpKind::DeviceCertificate,
            &entity,
            set_op(&envelope).unwrap(),
        )
        .unwrap();
    let view = IdentityView::load(&inner.store, &*dev.engine.shared().identity.secrets)
        .unwrap()
        .unwrap();
    let read = view.live_certificate("old-device").unwrap();
    assert_eq!(read.certificate.transport_ids, big);
    let list = lapis_domain::DeviceList {
        user_id: key.user_id(),
        version: "0000000000000001-000000".to_owned(),
        created_at_ms: 1,
        certificates: vec![envelope],
        revoked: Vec::new(),
    };
    assert_eq!(
        merge_device_lists(&list, &list).certificates,
        list.certificates
    );
}
