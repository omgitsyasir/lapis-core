use lapis_domain::{FriendState, KIND_PROFILE, KIND_REVOKED_TOKENS, OpKind, RevokedTokensPayload};
use serde_json::json;

use super::super::support_tests::{Fake, Kept, Other, code, drain, next, ready, record, tid, view};
use super::super::tokens::load_token;
use crate::user_identity::transport::apply_transport_ids;
use crate::{EngineEvent, FriendChange};

fn changed(events: &[EngineEvent]) -> Vec<FriendChange> {
    events
        .iter()
        .filter_map(|event| match event {
            EngineEvent::FriendChanged { state, .. } => Some(*state),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn friends_lists_records_in_the_documented_shape() {
    let (dev, clock) = ready().await;
    let other = Other::new();
    let devices: [(&str, &[&str]); 1] = [("phone", &["t-phone"])];
    other.add(&dev, FriendState::Friend, &devices);
    let profile = json!({
        "version": "0000000000000002-000000",
        "issuedAtMs": clock.now_ms(),
        "displayName": "Ada",
        "statusText": "",
        "storeIds": [],
        "relay": {"profile": false, "stats": false},
    });
    let bytes = other.wire(KIND_PROFILE, &serde_json::to_vec(&profile).unwrap());
    other.send(&dev, &bytes).await.unwrap();

    let friends = dev.engine.friends().await.unwrap();

    let expected = json!([{
        "userId": other.id,
        "fingerprint": other.id.fingerprint(),
        "state": "friend",
        "displayName": "Ada",
        "online": false,
        "addedAtMs": 1000,
        "devices": [
            {"deviceId": "phone", "transportIds": [tid("t-phone")], "direct": false},
        ],
    }]);
    assert_eq!(serde_json::to_value(friends).unwrap(), expected);
}

#[tokio::test]
async fn set_nickname_checks_the_user_and_the_name() {
    let (dev, _clock) = ready().await;
    let other = Other::new();
    let unknown = dev.engine.set_nickname(other.id.as_str(), Some("Bo")).await;
    assert_eq!(code(unknown.unwrap_err()).0, "friends.unknown");
    other.add(&dev, FriendState::Friend, &[]);
    let mut events = dev.engine.subscribe();
    let long = "x".repeat(65);
    for bad in [long.as_str(), "a\u{202e}b"] {
        let refused = dev.engine.set_nickname(other.id.as_str(), Some(bad)).await;
        let expected = (
            "document.invalid".to_owned(),
            json!({"paths": ["/nickname"]}),
        );
        assert_eq!(code(refused.unwrap_err()), expected);
    }

    let id = other.id.as_str();
    dev.engine.set_nickname(id, Some("  Bo ")).await.unwrap();
    assert_eq!(
        record(&dev, &other.id).unwrap().nickname.as_deref(),
        Some("Bo")
    );
    dev.engine.set_nickname(id, Some(" ")).await.unwrap();

    assert_eq!(record(&dev, &other.id).unwrap().nickname, None);
    assert_eq!(changed(&drain(&mut events)), [FriendChange::Friend; 2]);
}

#[tokio::test]
async fn accept_friend_accepts_only_an_incoming_request() {
    let (dev, _clock) = ready().await;
    let (asker, asked, gone) = (Other::new(), Other::new(), Other::new());
    asker.add(&dev, FriendState::Incoming, &[]);
    asked.add(&dev, FriendState::Outgoing, &[]);
    gone.add(&dev, FriendState::Blocked, &[]);

    dev.engine.accept_friend(asker.id.as_str()).await.unwrap();
    let outgoing = dev.engine.accept_friend(asked.id.as_str()).await;
    let blocked = dev.engine.accept_friend(gone.id.as_str()).await;

    let held = record(&dev, &asker.id).unwrap();
    assert_eq!(held.state, FriendState::Friend);
    let store = &dev.engine.shared().store;
    let token_id = held.token_for_them.unwrap();
    let (token, _) = load_token(store, &view(&dev), &token_id).unwrap().unwrap();
    assert_eq!(token.holder, asker.id);
    assert_eq!(code(outgoing.unwrap_err()).0, "friends.unknown");
    assert_eq!(code(blocked.unwrap_err()).0, "friends.blocked");
}

#[tokio::test]
async fn remove_friend_revokes_the_token_and_forgets_the_peers_without_telling_them() {
    let (dev, _clock) = ready().await;
    let other = Other::new();
    other.add(
        &dev,
        FriendState::Incoming,
        &[("a", &["t1"]), ("b", &["t2"])],
    );
    dev.engine.accept_friend(other.id.as_str()).await.unwrap();
    let token_id = record(&dev, &other.id).unwrap().token_for_them.unwrap();
    let sink = Kept::attach(&dev);
    let (_fake, mut heard) = Fake::attach(&dev);
    let mut events = dev.engine.subscribe();

    dev.engine.remove_friend(other.id.as_str()).await.unwrap();

    assert_eq!(record(&dev, &other.id), None);
    assert!(
        dev.engine
            .shared()
            .store
            .peer_key(&other.id)
            .unwrap()
            .is_none()
    );
    assert_eq!(changed(&drain(&mut events)), [FriendChange::None]);
    let revoked = sink.of(KIND_REVOKED_TOKENS);
    let (out, envelope) = revoked.first().expect("the list is sent");
    assert_eq!(out.ttl_seconds, Some(604_800));
    let list = RevokedTokensPayload::from_payload(&envelope.payload_bytes().unwrap()).unwrap();
    assert_eq!(list.ids, [token_id]);
    assert_eq!(next(&mut heard).await, "forget t1");
    assert_eq!(next(&mut heard).await, "forget t2");
    assert!(sink.of("friendRemove").is_empty());
}

#[tokio::test]
async fn declining_a_request_sends_nothing() {
    let (dev, _clock) = ready().await;
    let other = Other::new();
    other.add(&dev, FriendState::Incoming, &[("a", &["t1"])]);
    let sink = Kept::attach(&dev);
    let (_fake, mut heard) = Fake::attach(&dev);

    dev.engine.remove_friend(other.id.as_str()).await.unwrap();

    crate::test_remote::settle().await;
    assert!(
        heard.try_recv().is_err(),
        "a request's transports are only its claim"
    );
    assert!(sink.of(KIND_REVOKED_TOKENS).is_empty());
    let store = &dev.engine.shared().store;
    let lists = store.identity_ops(OpKind::RevokedTokens).unwrap();
    assert!(lists.is_empty());
}

#[tokio::test]
async fn own_device_transports_are_never_forgotten() {
    let (dev, _clock) = ready().await;
    let inner = dev.engine.shared();
    // One the certificate named before, and one it names now.
    apply_transport_ids(&inner, vec![tid("mine-old")])
        .await
        .unwrap();
    apply_transport_ids(&inner, vec![tid("mine-new")])
        .await
        .unwrap();
    let other = Other::new();
    let claimed: &[&str] = &["mine-old", "mine-new", "theirs"];
    other.add(&dev, FriendState::Friend, &[("a", claimed)]);
    let (_fake, mut heard) = Fake::attach(&dev);

    dev.engine.block(other.id.as_str()).await.unwrap();

    assert_eq!(next(&mut heard).await, "forget theirs");
    tokio::task::yield_now().await;
    assert!(heard.try_recv().is_err());
}

#[tokio::test]
async fn a_blocked_user_is_dropped_before_the_signature_check() {
    let (dev, _clock) = ready().await;
    let other = Other::new();
    other.add(&dev, FriendState::Friend, &[]);
    let mut envelope = other.key.sign_envelope(KIND_PROFILE, b"{}").unwrap();
    envelope.payload = lapis_domain::base64url_encode(b"[]");
    let forged = serde_json::to_vec(&envelope).unwrap();
    let checked = other.send(&dev, &forged).await;
    assert!(checked.is_err(), "the signature is checked for a friend");

    dev.engine.block(other.id.as_str()).await.unwrap();
    // Even were the key known again.
    other.register(&dev);

    let dropped = other.send(&dev, &forged).await.unwrap();
    assert_eq!(dropped, crate::user_documents::receive::Received::Dropped);
    let documents = dev.engine.friend_documents(other.id.as_str()).await;
    assert_eq!(code(documents.unwrap_err()).0, "friends.unknown");
}

#[tokio::test]
async fn block_keeps_a_record_and_unblock_removes_it() {
    let (dev, _clock) = ready().await;
    let (friend, stranger) = (Other::new(), Other::new());
    friend.add(&dev, FriendState::Friend, &[]);
    let id = stranger.id.as_str();
    let own = view(&dev).user_id;
    let mut events = dev.engine.subscribe();

    dev.engine.block(id).await.unwrap();
    let held = record(&dev, &stranger.id).unwrap();
    assert_eq!(held.state, FriendState::Blocked);
    let removed = dev.engine.remove_friend(id).await;
    assert_eq!(code(removed.unwrap_err()).0, "friends.blocked");
    let myself = dev.engine.block(own.as_str()).await;
    assert_eq!(code(myself.unwrap_err()).0, "friends.unknown");
    dev.engine.unblock(friend.id.as_str()).await.unwrap();
    dev.engine.unblock(id).await.unwrap();

    assert_eq!(record(&dev, &stranger.id), None);
    let kept = record(&dev, &friend.id).unwrap();
    assert_eq!(kept.state, FriendState::Friend);
    let expected = [FriendChange::Blocked, FriendChange::None];
    assert_eq!(changed(&drain(&mut events)), expected);
}
