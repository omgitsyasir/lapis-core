//! What a joining device does with grants that are not what `approve_join` writes.

use lapis_domain::{DiagnosticFilter, JoinGrantRecord, OpKind, base64url_decode, base64url_encode};

use super::api::set_op;
use super::join_api_tests::write_request;
use super::join_check::real_code;
use super::keys::load_user_key;
use super::keys::new_serial;
use super::seal::{new_join_pair, seal};
use super::test_support::{Dev, carry};
use super::view::IdentityView;
use crate::{IdentityState, JoinRequestDto};

/// A grant by `a` for `request`, sealed to `sealed_to`, with a certificate for `device`.
fn forge(a: &Dev, request_id: &str, sealed_to: &[u8; 32], device: &str) -> JoinGrantRecord {
    let inner = a.engine.shared();
    let key = load_user_key(&*a.secrets).unwrap().unwrap();
    let view = IdentityView::load(&inner.store, &*a.secrets)
        .unwrap()
        .unwrap();
    let now = inner.identity.now_ms();
    let certificate = key
        .certify(device, Vec::new(), &new_serial().unwrap(), now)
        .unwrap();
    let version = inner.store.newest_identity_hlc().unwrap().unwrap();
    let joining = Some((device, &certificate));
    let list = view
        .signed_device_list(&key, version, now, joining)
        .unwrap();
    JoinGrantRecord {
        request_id: request_id.to_owned(),
        sealed: base64url_encode(&seal(&key.secret(), sealed_to, request_id).unwrap()),
        certificate,
        device_list: list,
    }
}

fn put(a: &Dev, grant: &JoinGrantRecord) {
    let op = set_op(grant).unwrap();
    let store = &a.engine.shared().store;
    store
        .write_identity_op(OpKind::JoinGrant, &grant.request_id, op)
        .unwrap();
}

fn key_of(request: &JoinRequestDto) -> [u8; 32] {
    base64url_decode(&request.join_key)
        .unwrap()
        .try_into()
        .unwrap()
}

async fn badge(dev: &Dev) -> usize {
    let log = dev.engine.diagnostics(DiagnosticFilter::default()).await;
    let log = log.unwrap();
    log.iter().filter(|d| d.code == "identity.badGrant").count()
}

#[tokio::test]
async fn bad_grant() {
    let a = Dev::new().await;
    let IdentityState::Ready { user_id, .. } = a.engine.create_identity().await.unwrap() else {
        panic!("not ready");
    };
    let b = Dev::new().await;
    let request = b.engine.begin_join().await.unwrap();
    let (id, join_key) = (request.request_id.clone(), key_of(&request));
    carry(&b.engine, &a.engine).await;
    let (_, other_key) = new_join_pair().unwrap();

    // Sealed to another key, then with a certificate for another device: neither opens.
    put(&a, &forge(&a, &id, &other_key, &b.id));
    carry(&a.engine, &b.engine).await;
    assert_eq!(b.engine.identity().await.unwrap(), IdentityState::None);
    let error = b.engine.complete_join(&id).await.unwrap_err();
    assert_eq!(error.code, "identity.badGrant");
    put(&a, &forge(&a, &id, &join_key, "another-device"));
    carry(&a.engine, &b.engine).await;
    let error = b.engine.complete_join(&id).await.unwrap_err();
    assert_eq!(error.code, "identity.badGrant");
    assert!(!b.has_key());
    // The request is still open, and the failures were noted for the host.
    assert!(b.entries().contains(&format!("join/{id}")));
    assert!(badge(&b).await >= 1);

    // A good grant behind them is found: the others are still tried.
    put(&a, &forge(&a, &id, &join_key, &b.id));
    carry(&a.engine, &b.engine).await;
    let IdentityState::Ready {
        user_id: joined,
        device_id,
        ..
    } = b.engine.identity().await.unwrap()
    else {
        panic!("B did not join");
    };
    assert_eq!((joined, device_id), (user_id, b.id.clone()));
    assert_eq!(b.entries(), ["user-key"]);

    // A later grant for the completed request changes nothing.
    put(&a, &forge(&a, &id, &join_key, &b.id));
    carry(&a.engine, &b.engine).await;
    assert!(matches!(
        b.engine.identity().await.unwrap(),
        IdentityState::Ready { .. }
    ));
    assert_eq!(b.entries(), ["user-key"]);
    let again = b.engine.complete_join(&id).await.unwrap_err();
    assert_eq!(again.code, "identity.exists");
}

#[tokio::test]
async fn a_low_order_join_key_is_refused_and_nothing_is_granted() {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let id = write_request(&a, 1, "x", 0);
    let inner = a.engine.shared();
    let record = {
        let rows = inner.store.identity_ops(OpKind::JoinRequest).unwrap();
        serde_json::from_value(rows[0].value.clone().unwrap()).unwrap()
    };
    let code = real_code(&record);
    let error = a.engine.approve_join(&id, &code).await.unwrap_err();
    assert_eq!(error.code, "identity.badGrant");
    let grants = inner.store.identity_ops(OpKind::JoinGrant).unwrap();
    assert!(grants.is_empty());
}
