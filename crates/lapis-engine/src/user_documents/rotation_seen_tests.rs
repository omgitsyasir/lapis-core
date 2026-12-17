//! A friend's key rotation: remembered and reported, and nothing changes until accepted.

use lapis_domain::{
    KIND_KEY_ROTATION, KIND_KEY_ROTATION_ACCEPT, KeyRotationPayload, RotationAccept,
    base64url_encode,
};

use super::friend_helpers_tests::{Friend, code, deliver, drain, hash_of, png, reader, register};
use super::link_tests::{FakeLink, first_publication};
use super::receive::Received;
use crate::user_identity::api::require_ready;
use crate::user_identity::test_support::Dev;
use crate::{EngineEvent, LapisEngine};

/// What `old` says when it names `new`, with `edit` applied before the old key signs.
fn rotation(old: &Friend, new: &Friend, edit: impl FnOnce(&mut KeyRotationPayload)) -> Vec<u8> {
    let at_ms = old.clock.now_ms();
    let accept = RotationAccept {
        old_user_id: old.id.clone(),
        new_user_id: new.id.clone(),
        at_ms,
    };
    let accept = serde_json::to_vec(&accept).unwrap();
    let mut payload = KeyRotationPayload {
        version: old.version(),
        issued_at_ms: at_ms,
        old_user_id: old.id.clone(),
        new_user_id: new.id.clone(),
        new_public_key: base64url_encode(&new.key.public()),
        at_ms,
        accept: new.sign(KIND_KEY_ROTATION_ACCEPT, &accept),
    };
    edit(&mut payload);
    old.wire(KIND_KEY_ROTATION, &serde_json::to_vec(&payload).unwrap())
}

fn seen(events: Vec<EngineEvent>) -> usize {
    let is_seen = |e: &&EngineEvent| matches!(e, EngineEvent::IdentityRotationSeen { .. });
    events.iter().filter(is_seen).count()
}

#[tokio::test]
async fn a_rotation_is_remembered_and_changes_nothing_until_accepted() {
    let (dev, clock) = reader().await;
    let old = Friend::known(&dev, &clock);
    let new = Friend::new(&clock);
    let avatar = png(500);
    old.send(&dev, &old.profile_with_avatar(&avatar))
        .await
        .unwrap();
    for chunk in old.chunks(&avatar, &hash_of(&avatar)) {
        old.send(&dev, &chunk).await.unwrap();
    }
    let store = dev.engine.shared().store.clone();
    let before = store.documents_of(&old.id).unwrap();
    let mut events = dev.engine.subscribe();

    let statement = rotation(&old, &new, |_| {});
    let taken = old.send(&dev, &statement).await.unwrap();
    assert_eq!(taken, Received::stored("keyRotation"));
    // Heard again, as with every hello: nothing new and no fault.
    let again = old.send(&dev, &statement).await.unwrap();
    assert_eq!(again, Received::Stored { kinds: Vec::new() });
    assert_eq!(seen(drain(&mut events)), 1);
    assert_eq!(store.documents_of(&old.id).unwrap(), before);
    assert!(store.peer_key(&new.id).unwrap().is_none());
    let early = deliver(&dev, &new.id, &new.profile("Ada")).await.unwrap();
    assert!(matches!(early, Received::Unhandled { .. }));

    // It survives a restart.
    dev.engine.shutdown().await;
    let mut config = dev.bed.config();
    config.secret_store = dev.secrets.clone();
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    let held = engine.shared().store.pending_rotation(&old.id).unwrap();
    assert_eq!(held.unwrap().new_user_id, new.id);

    let mut events = engine.subscribe();
    let unknown = engine
        .accept_rotation(new.id.as_str(), old.id.as_str())
        .await;
    assert_eq!(unknown.unwrap_err().code, "friends.unknown");
    engine
        .accept_rotation(old.id.as_str(), new.id.as_str())
        .await
        .unwrap();
    let rotated = drain(&mut events)
        .into_iter()
        .any(|e| matches!(e, EngineEvent::FriendRotated { .. }));
    assert!(rotated);
    let store = engine.shared().store.clone();
    let moved = store.documents_of(&new.id).unwrap();
    assert_eq!(moved.len(), before.len());
    assert!(moved.iter().all(|row| row.envelope.is_none()));
    assert!(store.peer_avatar(&new.id).unwrap().is_some());
    assert!(store.pending_rotation(&old.id).unwrap().is_none());
    let found = engine.friend_documents(new.id.as_str()).await.unwrap();
    assert!(found.profile.unwrap().avatar_hash.is_some());
    let gone = engine.friend_documents(old.id.as_str()).await;
    assert_eq!(gone.unwrap_err().code, "friends.unknown");
    let again = engine
        .accept_rotation(old.id.as_str(), new.id.as_str())
        .await;
    assert_eq!(again.unwrap_err().code, "friends.unknown");
}

#[tokio::test]
async fn a_forged_rotation_stores_nothing_and_another_new_key_is_reported_again() {
    let (dev, clock) = reader().await;
    let old = Friend::known(&dev, &clock);
    let (new, other) = (Friend::new(&clock), Friend::new(&clock));
    let mut events = dev.engine.subscribe();

    let second = rotation(&old, &new, |p| {
        p.accept.sig = other.sign(KIND_KEY_ROTATION_ACCEPT, b"{}").sig;
    });
    let refused = code(old.send(&dev, &second).await);
    assert_eq!(refused.0, "document.badSignature");
    let mut first: serde_json::Value =
        serde_json::from_slice(&rotation(&old, &new, |_| {})).unwrap();
    first["sig"] = serde_json::json!(other.sign(KIND_KEY_ROTATION, b"{}").sig);
    let refused = code(old.send(&dev, &serde_json::to_vec(&first).unwrap()).await);
    assert_eq!(refused.0, "document.badSignature");
    let wrong_id = rotation(&old, &new, |p| p.new_user_id = other.id.clone());
    assert_eq!(code(old.send(&dev, &wrong_id).await).0, "document.invalid");
    let stranger = Friend::new(&clock);
    let unknown = rotation(&stranger, &new, |_| {});
    let unknown = stranger.send(&dev, &unknown).await.unwrap();
    assert_eq!(unknown, Received::Dropped);
    let store = dev.engine.shared().store.clone();
    assert!(store.pending_rotations().unwrap().is_empty());
    assert_eq!(seen(drain(&mut events)), 0);

    old.send(&dev, &rotation(&old, &new, |_| {})).await.unwrap();
    old.send(&dev, &rotation(&old, &other, |_| {}))
        .await
        .unwrap();
    assert_eq!(seen(drain(&mut events)), 2);
    let held = store.pending_rotation(&old.id).unwrap().unwrap();
    assert_eq!(held.new_user_id, other.id);
}

#[tokio::test]
async fn accepting_names_the_new_user_and_refuses_one_that_was_swapped() {
    let (dev, clock) = reader().await;
    let old = Friend::known(&dev, &clock);
    let (shown, swapped) = (Friend::new(&clock), Friend::new(&clock));
    old.send(&dev, &old.profile("Ada")).await.unwrap();
    old.send(&dev, &rotation(&old, &shown, |_| {}))
        .await
        .unwrap();
    // The statement is replaced between what the user was shown and the confirmation.
    old.send(&dev, &rotation(&old, &swapped, |_| {}))
        .await
        .unwrap();
    let store = dev.engine.shared().store.clone();
    let before = store.documents_of(&old.id).unwrap();
    let mut events = dev.engine.subscribe();

    for named in [shown.id.as_str(), "not a user id"] {
        let refused = dev.engine.accept_rotation(old.id.as_str(), named).await;
        assert_eq!(refused.unwrap_err().code, "friends.rotationMismatch");
    }
    assert!(drain(&mut events).is_empty());
    assert_eq!(store.documents_of(&old.id).unwrap(), before);
    assert!(store.peer_key(&shown.id).unwrap().is_none());
    assert!(store.peer_key(&swapped.id).unwrap().is_none());
    let held = store.pending_rotation(&old.id).unwrap().unwrap();
    assert_eq!(held.new_user_id, swapped.id);
}

#[tokio::test]
async fn an_accepted_statement_heard_again_is_dropped_not_handed_on() {
    let (dev, clock) = reader().await;
    let old = Friend::known(&dev, &clock);
    let new = Friend::new(&clock);
    let statement = rotation(&old, &new, |_| {});
    old.send(&dev, &statement).await.unwrap();
    dev.engine
        .accept_rotation(old.id.as_str(), new.id.as_str())
        .await
        .unwrap();
    let mut events = dev.engine.subscribe();
    let again = deliver(&dev, &new.id, &statement).await.unwrap();
    assert_eq!(again, Received::Dropped);
    assert!(drain(&mut events).is_empty());
}

#[tokio::test]
async fn a_friend_is_told_of_a_rotation_by_the_publication() {
    let (x, y) = (Dev::new().await, Dev::new().await);
    x.engine.create_identity().await.unwrap();
    y.engine.create_identity().await.unwrap();
    let old = require_ready(&x.engine.shared()).unwrap();
    let y_id = require_ready(&y.engine.shared()).unwrap().user_id;
    register(&y, &old.user_id, &old.public_key);
    let link = FakeLink::new();
    link.attach(&x.engine).await;
    link.attach(&y.engine).await;
    link.befriend(&old.user_id, &y_id);
    first_publication(&x.engine).await;

    x.engine.rotate_user_key().await.unwrap();
    while link.pump().await {}
    let new = require_ready(&x.engine.shared()).unwrap().user_id;
    let store = y.engine.shared().store.clone();
    let held = store.pending_rotation(&old.user_id).unwrap().unwrap();
    assert_eq!(held.new_user_id, new);
}
