//! A removal or a block, however it comes, takes what was known of the user's being online.

use lapis_domain::{FriendState, UserId};
use tokio::sync::broadcast::Receiver;

use super::contact::peer_seen;
use super::contact_tests::{known, only, over, profile, quiet, told};
use super::support_tests::{Other, drain, ready, tid};
use crate::test_remote::settle;
use crate::user_identity::test_support::{Dev, TestClock};
use crate::{EngineEvent, FriendChange};

/// A friend who is online by both rules.
async fn online(dev: &Dev, clock: &TestClock) -> (Other, Receiver<EngineEvent>) {
    let other = known(dev, FriendState::Friend);
    let mut events = dev.engine.subscribe();
    peer_seen(&dev.engine.shared(), tid("t1"), true).await;
    assert_eq!(told(&mut events).await, (true, None));
    over(dev, "t1", &profile(&other, clock)).await.unwrap();
    settle().await;
    drain(&mut events);
    (other, events)
}

/// Offline is told before the record is, and nothing else follows.
async fn left(events: &mut Receiver<EngineEvent>, user: &UserId, state: FriendChange) {
    settle().await;
    let heard: Vec<EngineEvent> = drain(events);
    let offline = heard.iter().position(|e| {
        matches!(e, EngineEvent::FriendPresenceChanged { user_id, online: false, .. }
            if user_id == user)
    });
    let changed = heard.iter().position(|e| {
        matches!(e, EngineEvent::FriendChanged { user_id, state: s }
            if user_id == user && *s == state)
    });
    assert!(offline.expect("told offline") < changed.expect("told of the record"));
    assert!(quiet(events).await);
}

/// A later contact of a user who is gone records nothing, and adding them again starts from
/// nothing.
async fn starts_again(
    dev: &Dev,
    clock: &TestClock,
    other: &Other,
    events: &mut Receiver<EngineEvent>,
) {
    let inner = dev.engine.shared();
    peer_seen(&inner, tid("t1"), true).await;
    clock.advance_ms(1000);
    let _ = over(dev, "t1", &profile(other, clock)).await;
    assert!(!inner.friends.contacts.direct(&[tid("t1")]));
    assert!(quiet(events).await);
    if dev
        .engine
        .friends()
        .await
        .unwrap()
        .iter()
        .any(|f| f.state == FriendState::Blocked)
    {
        assert!(!only(dev).await.online);
        dev.engine.unblock(other.id.as_str()).await.unwrap();
    }

    other.add(dev, FriendState::Friend, &[("f", &["t1"])]);

    let again = only(dev).await;
    assert!(!again.online);
    assert!(!again.devices[0].direct);
    peer_seen(&inner, tid("t1"), true).await;
    assert_eq!(told(events).await, (true, None));
}

#[tokio::test]
async fn a_block_takes_the_friend_offline_at_once() {
    let (dev, clock) = ready().await;
    let (other, mut events) = online(&dev, &clock).await;

    dev.engine.block(other.id.as_str()).await.unwrap();

    left(&mut events, &other.id, FriendChange::Blocked).await;
    starts_again(&dev, &clock, &other, &mut events).await;
    dev.engine.shutdown().await;
}

#[tokio::test]
async fn a_removal_takes_the_friend_offline_at_once() {
    let (dev, clock) = ready().await;
    let (other, mut events) = online(&dev, &clock).await;

    dev.engine.remove_friend(other.id.as_str()).await.unwrap();

    left(&mut events, &other.id, FriendChange::None).await;
    starts_again(&dev, &clock, &other, &mut events).await;
    dev.engine.shutdown().await;
}
