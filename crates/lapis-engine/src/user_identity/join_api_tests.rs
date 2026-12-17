use std::sync::Arc;

use lapis_domain::{JOIN_TTL_MS, JoinRequestRecord, OpKind, base64url_encode, is_request_id};
use lapis_extensions::SecretStore;

use super::api::set_op;
use super::keys::SERVICE;
use super::test_support::{Dev, TestClock, carry, exchange};
use crate::test_support::until;
use crate::{EngineError, EngineEvent, IdentityState, IdentityStateKind};

/// One more millisecond than a request lives.
const PAST: i64 = JOIN_TTL_MS + 1;

pub(super) fn typed(code: &str) -> String {
    code.replace('-', "").to_lowercase()
}

/// A request another device might have made, written into `dev`'s mailbox.
pub(super) fn write_request(dev: &Dev, n: u32, device: &str, key: u8) -> String {
    let inner = dev.engine.shared();
    let now = inner.identity.now_ms();
    let record = JoinRequestRecord {
        request_id: format!("00000000-0000-4000-8000-{n:012x}"),
        device_id: device.to_owned(),
        join_key: base64url_encode(&[key; 32]),
        name: "Laptop".into(),
        os: "linux".into(),
        created_at_ms: now + i64::from(n),
        expires_at_ms: now + i64::from(n) + JOIN_TTL_MS,
    };
    let op = set_op(&record).unwrap();
    let id = record.request_id.clone();
    inner
        .store
        .write_identity_op(OpKind::JoinRequest, &id, op)
        .unwrap();
    id
}

pub(super) fn is_open(dev: &Dev, kind: OpKind, id: &str) -> bool {
    let rows = dev.engine.shared().store.identity_ops(kind).unwrap();
    rows.iter().any(|r| r.entity == id && r.value.is_some())
}

/// A ready device, and one that has asked to join with its request already at the first.
async fn asking() -> (Dev, Dev, crate::JoinRequestDto) {
    let a = Dev::new().await;
    a.engine.create_identity().await.unwrap();
    let b = Dev::new().await;
    let request = b.engine.begin_join().await.unwrap();
    carry(&b.engine, &a.engine).await;
    (a, b, request)
}

#[tokio::test]
async fn join_end_to_end() {
    let a = Dev::new().await;
    let created = a.engine.create_identity().await.unwrap();
    let b = Dev::new().await;
    let (mut a_events, mut b_events) = (a.engine.subscribe(), b.engine.subscribe());

    let request = b.engine.begin_join().await.unwrap();
    assert!(is_request_id(&request.request_id));
    assert_eq!(request.code.len(), 11);
    assert_eq!(request.code.as_bytes()[5], b'-');
    // The code is in the result a host shows, and in no log line of it.
    assert_eq!(
        serde_json::to_value(&request).unwrap()["code"],
        request.code
    );
    assert!(!format!("{request:?}").contains(&request.code));
    assert_eq!(request.device_id, b.id);
    assert_eq!(request.expires_at_ms - request.created_at_ms, JOIN_TTL_MS);
    let entry = format!("join/{}", request.request_id);
    assert!(b.secrets.get(SERVICE, &entry).unwrap().is_some());
    // The one-time key is not a user key: B has no identity yet.
    assert_eq!(b.engine.identity().await.unwrap(), IdentityState::None);

    carry(&b.engine, &a.engine).await;
    let seen = until(&mut a_events, |e| {
        matches!(e, EngineEvent::JoinRequested { .. })
    })
    .await;
    let told = seen.last().unwrap();
    let json = serde_json::to_string(told).unwrap();
    assert!(!json.contains(&request.code) && !json.contains(&typed(&request.code).to_uppercase()));
    assert!(
        matches!(told, EngineEvent::JoinRequested { request_id, device_id, .. }
            if *request_id == request.request_id && *device_id == b.id)
    );
    let listed = a.engine.join_requests().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].request_id, request.request_id);
    let json = serde_json::to_value(&listed).unwrap();
    assert!(json[0].get("code").is_none());
    assert_eq!(json[0]["createdAtMs"], request.created_at_ms);
    assert_eq!(json[0]["expiresAtMs"], request.expires_at_ms);

    // Typed in lower case without the dash.
    a.engine
        .approve_join(&request.request_id, &typed(&request.code))
        .await
        .unwrap();
    assert!(a.engine.join_requests().await.unwrap().is_empty());
    carry(&a.engine, &b.engine).await;
    until(&mut b_events, |e| {
        *e == EngineEvent::IdentityChanged {
            state: IdentityStateKind::Ready,
        }
    })
    .await;

    let IdentityState::Ready {
        user_id, device_id, ..
    } = b.engine.identity().await.unwrap()
    else {
        panic!("B did not become ready");
    };
    let IdentityState::Ready { user_id: first, .. } = created else {
        panic!("A is not ready");
    };
    assert_eq!((user_id, device_id), (first, b.id.clone()));
    exchange(&a.engine, &b.engine).await;
    for dev in [&a, &b] {
        let IdentityState::Ready { devices, .. } = dev.engine.identity().await.unwrap() else {
            panic!("not ready");
        };
        let mut ids: Vec<_> = devices.iter().map(|d| d.device_id.clone()).collect();
        ids.sort();
        let mut both = vec![a.id.clone(), b.id.clone()];
        both.sort();
        assert_eq!(ids, both);
    }
    // The mailbox is cleaned and the one-time key is gone; the user key is kept.
    for dev in [&a, &b] {
        assert!(!is_open(dev, OpKind::JoinRequest, &request.request_id));
        assert!(!is_open(dev, OpKind::JoinGrant, &request.request_id));
    }
    assert_eq!(b.entries(), ["user-key"]);
    // A used request is stale, however it is asked.
    let used = a
        .engine
        .approve_join(&request.request_id, &request.code)
        .await;
    assert_eq!(used.unwrap_err().code, "join.stale");
}

#[tokio::test]
async fn second_mismatch_cancels_with_join_cancelled() {
    let (a, b, request) = asking().await;
    let first = a
        .engine
        .approve_join(&request.request_id, "AAAAA-AAAAA")
        .await;
    assert_eq!(first.unwrap_err().code, "join.codeMismatch");
    // Nothing changed: it is still open and has no grant.
    assert_eq!(a.engine.join_requests().await.unwrap().len(), 1);
    assert!(!is_open(&a, OpKind::JoinGrant, &request.request_id));

    let second = a
        .engine
        .approve_join(&request.request_id, "BBBBB-BBBBB")
        .await;
    let error: EngineError = second.unwrap_err();
    assert_eq!(error.code, "join.cancelled");
    assert_eq!(error.data.unwrap()["reason"], "codeMismatch");
    assert!(a.engine.join_requests().await.unwrap().is_empty());

    let third = a
        .engine
        .approve_join(&request.request_id, &request.code)
        .await;
    assert_eq!(third.unwrap_err().code, "join.stale");
    // The joiner sees its request gone and must begin again.
    carry(&a.engine, &b.engine).await;
    let gone = b.engine.complete_join(&request.request_id).await;
    assert_eq!(gone.unwrap_err().code, "identity.joinExpired");
}

#[tokio::test]
async fn mismatch_and_limits() {
    let (a, b, request) = asking().await;
    // A rejected request is stale; an unknown one is expired.
    a.engine.reject_join(&request.request_id).await.unwrap();
    let rejected = a
        .engine
        .approve_join(&request.request_id, &request.code)
        .await;
    assert_eq!(rejected.unwrap_err().code, "join.stale");
    let again = a.engine.reject_join(&request.request_id).await;
    assert_eq!(again.unwrap_err().code, "join.stale");
    let unknown = a
        .engine
        .reject_join("00000000-0000-4000-8000-0000000000ff")
        .await;
    assert_eq!(unknown.unwrap_err().code, "identity.joinExpired");
    let none = a.engine.approve_join("not-a-request", "AAAAA-AAAAA").await;
    assert_eq!(none.unwrap_err().code, "identity.joinExpired");

    // Once B has heard that, it has no open request and may make three, but not a fourth.
    carry(&a.engine, &b.engine).await;
    for _ in 0..3 {
        b.engine.begin_join().await.unwrap();
    }
    let fourth = b.engine.begin_join().await.unwrap_err();
    assert_eq!(fourth.code, "join.tooMany");

    // Ten open requests in all are the most, whoever made them.
    let c = Dev::new().await;
    for n in 0..9u32 {
        write_request(&c, 100 + n, &format!("far-{n}"), 7);
    }
    c.engine.begin_join().await.unwrap();
    let eleventh = c.engine.begin_join().await.unwrap_err();
    assert_eq!(eleventh.code, "join.tooMany");
}

#[tokio::test]
async fn expiry() {
    let clock = TestClock::new();
    let shared: Arc<dyn crate::Clock> = clock.clone();
    let a = Dev::with(|c| c.clock = Arc::clone(&shared)).await;
    a.engine.create_identity().await.unwrap();
    let b = Dev::with(|c| c.clock = Arc::clone(&shared)).await;
    let first = b.engine.begin_join().await.unwrap();
    carry(&b.engine, &a.engine).await;
    let entry = format!("join/{}", first.request_id);
    assert!(b.secrets.get(SERVICE, &entry).unwrap().is_some());

    clock.advance_ms(PAST);
    let late = a.engine.approve_join(&first.request_id, &first.code).await;
    assert_eq!(late.unwrap_err().code, "identity.joinExpired");
    // Seen to expire: from now on it is stale, for 24 hours.
    let after = a.engine.approve_join(&first.request_id, &first.code).await;
    assert_eq!(after.unwrap_err().code, "join.stale");
    // A's sweep leaves B's records alone.
    assert!(is_open(&a, OpKind::JoinRequest, &first.request_id));
    assert!(a.engine.join_requests().await.unwrap().is_empty());
    assert!(is_open(&a, OpKind::JoinRequest, &first.request_id));

    let done = b.engine.complete_join(&first.request_id).await;
    assert_eq!(done.unwrap_err().code, "identity.joinExpired");
    assert!(b.secrets.get(SERVICE, &entry).unwrap().is_none());
    // B cleans its own expired record when it asks again.
    assert!(is_open(&b, OpKind::JoinRequest, &first.request_id));
    let second = b.engine.begin_join().await.unwrap();
    assert!(!is_open(&b, OpKind::JoinRequest, &first.request_id));
    assert!(is_open(&b, OpKind::JoinRequest, &second.request_id));

    // A grant A wrote is cleaned by A once its request has run out.
    carry(&b.engine, &a.engine).await;
    a.engine
        .approve_join(&second.request_id, &second.code)
        .await
        .unwrap();
    assert!(is_open(&a, OpKind::JoinGrant, &second.request_id));
    clock.advance_ms(PAST);
    a.engine.join_requests().await.unwrap();
    assert!(!is_open(&a, OpKind::JoinGrant, &second.request_id));
}
