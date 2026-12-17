use lapis_domain::TransportId;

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

fn certificate(dev: &Dev) -> lapis_domain::DeviceCertificate {
    let inner = dev.engine.shared();
    let view = IdentityView::load(&inner.store, &*dev.secrets)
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
