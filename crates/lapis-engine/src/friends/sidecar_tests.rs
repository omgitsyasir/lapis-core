//! The friends transport over a fake `Service` sidecar.

use lapis_domain::transport_base64_decode;
use lapis_domain::transport_base64_encode;
use serde_json::{Value, json};

use super::support_tests::tid;
use super::transport::{down, up};
use crate::EngineEvent;
use crate::test_poll::{eventually, has_code};
use crate::test_remote::settle;
use crate::test_service::{Rig, SVC};
use crate::user_identity::view::IdentityView;

/// An engine with a ready identity whose running service holds `friends`.
pub(super) async fn rig() -> Rig {
    let rig = Rig::with(|m| m["permissions"] = json!(["network", "friends"])).await;
    rig.engine.create_identity().await.unwrap();
    attached(&rig).await;
    rig
}

pub(super) async fn attached(rig: &Rig) {
    let what = "the friends transport";
    eventually(what, || async { transport_of(rig) }).await;
    // What a transport that just came up sends is out before a test adds friends.
    let inner = rig.engine.shared();
    // Queued is not out: the outbox reads the friends only when it splits a message.
    let outbox = &inner.friends.outbox;
    eventually("the outbox", || async { outbox.drained() }).await;
}

fn transport_of(rig: &Rig) -> bool {
    rig.engine.shared().friends.transport().is_some()
}

pub(super) fn own_view(rig: &Rig) -> IdentityView {
    let inner = rig.engine.shared();
    let view = IdentityView::load(&inner.store, &*rig.engine.shared().identity.secrets);
    view.unwrap().unwrap()
}

/// Waits for `count` calls of `method` and returns their params.
pub(super) async fn calls(rig: &Rig, method: &str, count: usize) -> Vec<Value> {
    let enough = || async { rig.sidecar.params_of(method).len() >= count };
    eventually(method, enough).await;
    rig.sidecar.params_of(method)
}

pub(super) fn message_of(params: &Value) -> Vec<u8> {
    transport_base64_decode(params["message"].as_str().unwrap()).unwrap()
}

pub(super) fn receive_from(rig: &Rig, transport: &str, message: &[u8]) {
    let params = json!({
        "transport": tid(transport),
        "message": transport_base64_encode(message),
    });
    rig.sidecar.say("friend.received", params);
}

fn own_certificate_ids(rig: &Rig) -> Vec<String> {
    let view = own_view(rig);
    let device = rig.engine.shared().device_id.clone();
    let held = view.live_certificate(&device).unwrap();
    let ids = held.certificate.transport_ids.iter();
    ids.map(|id| id.id.clone()).collect()
}

pub(super) async fn say_ids(rig: &Rig, id: &str) {
    rig.sidecar
        .say("friend.transportIds", json!({ "ids": [tid(id)] }));
    let listed = || async { own_certificate_ids(rig) == [id] };
    eventually("the certificate with the transport", listed).await;
}

/// The methods of the notifications the host heard until `marker`.
async fn host_heard(
    events: &mut tokio::sync::broadcast::Receiver<EngineEvent>,
    marker: &str,
) -> Vec<String> {
    let seen = crate::test_support::until(
        events,
        |e| matches!(e, EngineEvent::ExtensionNotification { method, .. } if method == marker),
    )
    .await;
    seen.into_iter()
        .filter_map(|e| match e {
            EngineEvent::ExtensionNotification { method, .. } => Some(method),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn friend_notifications_are_never_host_events_nor_counted() {
    let rig = rig().await;
    let mut events = rig.engine.subscribe();
    for _ in 0..30 {
        rig.sidecar
            .say("friend.peerSeen", json!({ "online": true }));
    }
    say_ids(&rig, "me").await;
    rig.sidecar.say("marker", json!({}));

    assert_eq!(host_heard(&mut events, "marker").await, ["marker"]);
    assert!(!has_code(&rig.engine, "extension.notificationDropped").await);
    rig.engine.shutdown().await;
}

#[tokio::test]
async fn a_service_without_the_friends_permission_is_not_heard_and_carries_nothing() {
    let rig = Rig::new().await;
    rig.engine.create_identity().await.unwrap();
    eventually("the service", || async { rig.running() }).await;
    let mut events = rig.engine.subscribe();

    for _ in 0..2 {
        let ids = json!({ "ids": [tid("me")] });
        rig.sidecar.say("friend.transportIds", ids);
    }
    rig.sidecar.say("marker", json!({}));

    assert_eq!(host_heard(&mut events, "marker").await, ["marker"]);
    settle().await;
    assert!(own_certificate_ids(&rig).is_empty());
    assert!(!transport_of(&rig));
    let refused = rig.engine.create_invite(3600).await.unwrap_err();
    assert_eq!(refused.code, "friends.noTransport");
    assert!(has_code(&rig.engine, "extension.notificationDropped").await);
    rig.engine.shutdown().await;
}

#[tokio::test]
async fn a_host_cannot_call_friend_methods() {
    let rig = rig().await;

    let refused = rig.call("friend.send", json!({})).await.unwrap_err();

    assert_eq!(refused.code, "extension.callNotAllowed");
    assert!(rig.sidecar.params_of("friend.send").is_empty());
    rig.engine.shutdown().await;
}

#[tokio::test]
async fn disabling_the_service_leaves_no_transport() {
    let rig = rig().await;

    rig.engine.set_enabled(SVC, false).await.unwrap();

    let gone = || async { !transport_of(&rig) };
    eventually("no transport", gone).await;
    let refused = rig.engine.create_invite(3600).await.unwrap_err();
    assert_eq!(refused.code, "friends.noTransport");
    rig.engine.shutdown().await;
}

#[tokio::test]
async fn the_lowest_extension_id_carries_and_a_conflict_is_said_once() {
    let rig = rig().await;
    let inner = rig.engine.shared();

    up(&inner, "Zed");
    up(&inner, "Alpha");
    up(&inner, "Alpha");

    assert_eq!(inner.friends.carrier().as_deref(), Some("alpha"));
    let logged = || async { has_code(&rig.engine, "friends.transportConflict").await };
    eventually("the conflict", logged).await;
    let all = rig.engine.diagnostics(Default::default()).await.unwrap();
    let said = all.iter().filter(|d| d.code == "friends.transportConflict");
    assert_eq!(said.count(), 1);
    for id in ["alpha", "Zed", SVC] {
        down(&inner, id);
    }
    assert!(!transport_of(&rig));
    rig.engine.shutdown().await;
}
