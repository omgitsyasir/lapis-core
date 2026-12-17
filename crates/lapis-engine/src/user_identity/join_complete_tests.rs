//! A join completes although garbled ops for the same entities sit in the log: only a version
//! that verifies counts as held (`protocol/v1/lapis-identity.md` §5, §7.4).

use lapis_domain::{ChangeBatch, SignedEnvelope};
use lapis_domain::{
    DeviceCertificate, Hlc, OpChange, OpKind, SyncOp, UserKeyRecord, VersionVector,
    certificate_entity,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::keys::verify_envelope;
use super::test_support::Dev;
use super::view::IdentityView;
use crate::IdentityState;

/// Only the ops of `kinds` that `from` wrote, applied to `to`.
async fn carry_kinds(from: &Dev, to: &Dev, kinds: &[&str]) {
    let mut batch = from
        .engine
        .export_changes(VersionVector::new(), None)
        .await
        .unwrap();
    batch
        .ops
        .retain(|op| kinds.iter().any(|k| op["kind"] == *k));
    to.engine.apply_changes(batch).await.unwrap();
}

fn view(dev: &Dev) -> IdentityView {
    let inner = dev.engine.shared();
    IdentityView::load(&inner.store, &*dev.secrets)
        .unwrap()
        .unwrap()
}

fn garbage() -> Value {
    json!({"junk": 1})
}

/// Garbled ops written on B itself, before any real one reaches it.
fn write_garbled(b: &Dev, user_id: &str) {
    let store = &b.engine.shared().store;
    let own = format!("{user_id}/{}", b.id);
    let ops = vec![
        (
            OpKind::UserKey,
            user_id.to_owned(),
            OpChange::Set(garbage()),
        ),
        (OpKind::DeviceCertificate, own, OpChange::Set(garbage())),
    ];
    store.write_identity_ops(ops).unwrap();
}

/// Garbled ops that arrive through sync with a clock four minutes ahead of everything else.
async fn inject_ahead(b: &Dev, user_id: &str) {
    let ahead = chrono::Utc::now().timestamp_millis() + 4 * 60_000;
    let hlc = Hlc::new(u64::try_from(ahead).unwrap(), 0);
    let own = format!("{user_id}/{}", b.id);
    let op = |kind, entity: &str, n: u32| {
        let hlc = Hlc::new(hlc.wall, n);
        let op = SyncOp::local("forger", hlc, kind, entity, "", OpChange::Set(garbage()));
        serde_json::to_value(op).unwrap()
    };
    let ops = vec![
        op(OpKind::UserKey, user_id, 0),
        op(OpKind::DeviceCertificate, &own, 1),
    ];
    let next = VersionVector::from([("forger".to_owned(), Hlc::new(hlc.wall, 1).to_string())]);
    let batch = ChangeBatch {
        batch_id: Uuid::new_v4(),
        schema: lapis_domain::OP_SCHEMA,
        ops,
        next,
        more: false,
    };
    b.engine.apply_changes(batch).await.unwrap();
}

/// A is ready and B asked to join; the garbling runs before A approves; only A's grant is
/// carried to B, so B must write the real `userKey` op and certificates itself.
async fn join_with(ahead: bool) {
    let a = Dev::new().await;
    let IdentityState::Ready { user_id, .. } = a.engine.create_identity().await.unwrap() else {
        panic!("A is not ready");
    };
    let user_id = user_id.to_string();
    let b = Dev::new().await;
    let request = b.engine.begin_join().await.unwrap();
    super::test_support::carry(&b.engine, &a.engine).await;
    if ahead {
        inject_ahead(&b, &user_id).await;
    } else {
        write_garbled(&b, &user_id);
    }
    a.engine
        .approve_join(&request.request_id, &request.code)
        .await
        .unwrap();
    carry_kinds(&a, &b, &["joinGrant"]).await;

    let IdentityState::Ready { device_id, .. } = b.engine.identity().await.unwrap() else {
        panic!("B did not join");
    };
    assert_eq!(device_id, b.id);
    let inner = b.engine.shared();
    let keys = inner.store.identity_all_versions(OpKind::UserKey).unwrap();
    let verifies = keys.iter().any(|row| {
        let record = row
            .value
            .clone()
            .and_then(|v| serde_json::from_value::<UserKeyRecord>(v).ok());
        record.is_some_and(|r| r.user_id.as_str() == user_id && r.checked_public_key().is_ok())
    });
    assert!(verifies, "no userKey version of B verifies");
    let live = view(&b);
    assert!(live.live_certificate(&b.id).is_some());
    let a_id = a.id.clone();
    assert!(live.live_certificate(&a_id).is_some(), "A is not live on B");
    // The certificate op of B's own entity that verifies is the one the join wrote.
    let own = certificate_entity(&live.user_id, &b.id);
    let versions = inner
        .store
        .identity_op_versions(OpKind::DeviceCertificate, &own)
        .unwrap();
    let public = live_public(&live);
    let good = versions.iter().any(|row| {
        let envelope = row
            .value
            .clone()
            .and_then(|v| serde_json::from_value::<SignedEnvelope>(v).ok());
        envelope
            .and_then(|e| verify_envelope(&e, &public).ok())
            .and_then(|p| DeviceCertificate::from_payload(&p).ok())
            .is_some_and(|c| c.device_id == b.id)
    });
    assert!(good, "B's own certificate does not verify");
}

fn live_public(view: &IdentityView) -> [u8; 32] {
    view.public_key
}

#[tokio::test]
async fn garbled_ops_never_hide_the_real_ones() {
    join_with(false).await;
}

#[tokio::test]
async fn garbled_ops_four_minutes_ahead_never_hide_the_real_ones() {
    join_with(true).await;
}
