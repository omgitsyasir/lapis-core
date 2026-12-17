use lapis_domain::OpKind;

use crate::user_identity::join_api_tests::write_request;
use crate::user_identity::test_support::{Dev, PASSPHRASE, carry, pair};
use crate::{EngineEvent, IdentityState, IdentityStateKind};

#[tokio::test]
async fn a_merge_without_identity_ops_announces_nothing() {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let b = Dev::new().await;
    let mut events = a.engine.subscribe();
    carry(&b.engine, &a.engine).await;
    while let Ok(event) = events.try_recv() {
        assert!(
            !matches!(event, EngineEvent::IdentityChanged { .. }),
            "{event:?}"
        );
    }
}

#[tokio::test]
async fn being_revoked_deletes_the_key_and_sets_the_marker_once() {
    let (a, b) = pair().await;
    a.engine.revoke_device(&b.id).await.unwrap();
    let mut events = b.engine.subscribe();
    carry(&a.engine, &b.engine).await;
    carry(&a.engine, &b.engine).await;
    assert!(!b.has_key());
    assert_eq!(b.engine.identity().await.unwrap(), IdentityState::None);
    let mut told = 0;
    while let Ok(event) = events.try_recv() {
        if event
            == (EngineEvent::IdentityChanged {
                state: IdentityStateKind::None,
            })
        {
            told += 1;
        }
    }
    assert_eq!(told, 1);
    let store = &b.engine.shared().store;
    assert_eq!(
        store.identity_ops(OpKind::DeviceRevocation).unwrap().len(),
        1
    );
}

#[tokio::test]
async fn ops_that_do_not_verify_are_noted_once_in_the_log() {
    let (a, _b) = pair().await;
    let inner = a.engine.shared();
    // A certificate nobody signed.
    let stranger = crate::user_identity::keys::UserKey::from_secret(&[3; 32]);
    let mut forged = stranger
        .certify("dev-x", Vec::new(), "0123456789abcdef", 5)
        .unwrap();
    let ours = crate::user_identity::keys::load_user_key(&*a.secrets)
        .unwrap()
        .unwrap();
    forged.user_id = ours.user_id();
    let entity = lapis_domain::certificate_entity(&ours.user_id(), "dev-x");
    let change = crate::user_identity::api::set_op(&forged).unwrap();
    inner
        .store
        .write_identity_op(OpKind::DeviceCertificate, &entity, change)
        .unwrap();
    for _ in 0..3 {
        assert!(a.engine.identity().await.is_ok());
    }
    let filter = lapis_domain::DiagnosticFilter::default();
    let noted = a.engine.diagnostics(filter).await.unwrap();
    let count = noted
        .iter()
        .filter(|d| d.code == "identity.badSignature")
        .count();
    assert_eq!(count, 1);
    let _ = PASSPHRASE;
}

fn told(events: &mut tokio::sync::broadcast::Receiver<EngineEvent>) -> Vec<String> {
    let mut ids = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let EngineEvent::JoinRequested { request_id, .. } = event {
            ids.push(request_id);
        }
    }
    ids.sort();
    ids
}

#[tokio::test]
async fn join_requests_are_told_once_and_the_oldest_extras_are_ignored() {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    // Four open requests of one device and one of another, as a peer would send them.
    let c = Dev::new().await;
    let ids: Vec<String> = (1..=4).map(|n| write_request(&c, n, "x", 1)).collect();
    let other = write_request(&c, 5, "y", 2);
    let mut events = a.engine.subscribe();
    carry(&c.engine, &a.engine).await;
    // The oldest of the four is neither announced nor approvable.
    let mut wanted = vec![ids[1].clone(), ids[2].clone(), ids[3].clone(), other];
    wanted.sort();
    assert_eq!(told(&mut events), wanted);
    let listed = a.engine.join_requests().await.unwrap();
    let mut listed: Vec<String> = listed.into_iter().map(|r| r.request_id).collect();
    listed.sort();
    assert_eq!(listed, wanted);
    let ignored = a.engine.approve_join(&ids[0], "AAAAA-AAAAA").await;
    assert_eq!(ignored.unwrap_err().code, "identity.joinExpired");

    // The same records again, in a later merge, are not told again.
    carry(&c.engine, &a.engine).await;
    write_request(&c, 6, "z", 3);
    carry(&c.engine, &a.engine).await;
    assert_eq!(told(&mut events).len(), 1);
}

#[tokio::test]
async fn a_device_that_cannot_grant_announces_nothing() {
    let b = Dev::new().await;
    let c = Dev::new().await;
    write_request(&c, 1, "x", 1);
    let mut events = b.engine.subscribe();
    carry(&c.engine, &b.engine).await;
    assert!(told(&mut events).is_empty());
}
