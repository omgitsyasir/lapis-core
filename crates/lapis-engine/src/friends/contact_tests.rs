//! Who is online and which devices are direct.

use std::time::Duration;

use lapis_domain::{
    FriendState, GameRef, Hlc, KIND_PRESENCE, KIND_PROFILE, PresencePayload, PresenceState,
    ProfilePayload, SignedEnvelope,
};
use tokio::sync::broadcast::Receiver;

use super::contact::peer_seen;
use super::mapping::peer_of;
use super::support_tests::{Other, drain, ready, tid};
use super::{FriendDto, inbound};
use crate::EngineEvent;
use crate::test_remote::settle;
use crate::test_support::until;
use crate::user_documents::codes::DocumentError;
use crate::user_documents::receive::Received;
use crate::user_identity::test_support::{Dev, TestClock};

/// Takes in `bytes` as the inbox does when they come over `via`.
pub(super) async fn over(dev: &Dev, via: &str, bytes: &[u8]) -> Result<Received, DocumentError> {
    let inner = dev.engine.shared();
    let signer = serde_json::from_slice::<SignedEnvelope>(bytes).ok();
    let via = tid(via);
    let peer = peer_of(&inner, &via, signer.as_ref().map(|e| &e.user_id)).unwrap();
    inbound::take(&inner, peer, Some(via), bytes).await
}

pub(super) fn profile(other: &Other, clock: &TestClock) -> Vec<u8> {
    let now = clock.now_ms();
    let payload = ProfilePayload::new(Hlc::new(now as u64, 0), now, "Sam");
    other.wire(KIND_PROFILE, &serde_json::to_vec(&payload).unwrap())
}

fn presence(other: &Other, clock: &TestClock, game: Option<&str>) -> Vec<u8> {
    let now = clock.now_ms();
    let payload = PresencePayload {
        version: Hlc::new(now as u64, 0).to_string(),
        issued_at_ms: now,
        state: match game {
            Some(_) => PresenceState::InGame,
            None => PresenceState::Online,
        },
        game: game.map(named),
        last_seen_ms: now,
        devices: None,
    };
    other.wire(KIND_PRESENCE, &serde_json::to_vec(&payload).unwrap())
}

fn named(name: &str) -> GameRef {
    GameRef {
        canonical_id: format!("providera:{name}"),
        name: name.to_owned(),
    }
}

/// A friend of `dev` with the devices `f` on `t1` and `g` on `t2`.
pub(super) fn known(dev: &Dev, state: FriendState) -> Other {
    let other = Other::new();
    other.add(dev, state, &[("f", &["t1", "t2"])]);
    other
}

pub(super) async fn only(dev: &Dev) -> FriendDto {
    let mut friends = dev.engine.friends().await.unwrap();
    assert_eq!(friends.len(), 1);
    friends.remove(0)
}

/// `online` and `inGame` of the next presence event.
pub(super) async fn told(events: &mut Receiver<EngineEvent>) -> (bool, Option<GameRef>) {
    let presence = |e: &EngineEvent| matches!(e, EngineEvent::FriendPresenceChanged { .. });
    match until(events, presence).await.pop() {
        Some(EngineEvent::FriendPresenceChanged {
            online, in_game, ..
        }) => (online, in_game),
        other => panic!("no presence event: {other:?}"),
    }
}

/// Whether no presence event waits, a tick of the watcher later.
pub(super) async fn quiet(events: &mut Receiver<EngineEvent>) -> bool {
    tokio::time::sleep(Duration::from_millis(1200)).await;
    settle().await;
    let presence = |e: &EngineEvent| matches!(e, EngineEvent::FriendPresenceChanged { .. });
    !drain(events).iter().any(presence)
}

#[tokio::test]
async fn peer_seen_online_makes_a_friend_online_and_direct_and_offline_ends_it_at_once() {
    let (dev, _clock) = ready().await;
    known(&dev, FriendState::Friend);
    let inner = dev.engine.shared();
    let mut events = dev.engine.subscribe();
    assert!(!only(&dev).await.online);

    peer_seen(&inner, tid("t1"), true).await;

    assert_eq!(told(&mut events).await, (true, None));
    let seen = only(&dev).await;
    assert!(seen.online);
    let direct: Vec<bool> = seen.devices.iter().map(|d| d.direct).collect();
    assert_eq!(direct, [true]);
    peer_seen(&inner, tid("t1"), true).await;
    assert!(quiet(&mut events).await, "told once");

    peer_seen(&inner, tid("t1"), false).await;

    assert_eq!(told(&mut events).await, (false, None));
    let gone = only(&dev).await;
    assert!(!gone.online);
    assert!(gone.devices[0].direct, "reached since start");
    dev.engine.shutdown().await;
}

#[tokio::test]
async fn a_request_is_never_online_until_it_is_a_friend() {
    let (dev, _clock) = ready().await;
    let other = known(&dev, FriendState::Incoming);
    let inner = dev.engine.shared();
    let mut events = dev.engine.subscribe();

    peer_seen(&inner, tid("t1"), true).await;

    assert!(quiet(&mut events).await);
    assert!(!only(&dev).await.online);
    dev.engine.accept_friend(other.id.as_str()).await.unwrap();
    assert_eq!(told(&mut events).await, (true, None));
    dev.engine.shutdown().await;
}

#[tokio::test]
async fn the_game_of_a_fresh_presence_is_told_on_each_change() {
    let (dev, clock) = ready().await;
    let other = known(&dev, FriendState::Friend);
    let inner = dev.engine.shared();
    let mut events = dev.engine.subscribe();
    peer_seen(&inner, tid("t1"), true).await;
    assert_eq!(told(&mut events).await, (true, None));

    let playing = presence(&other, &clock, Some("One"));
    over(&dev, "t1", &playing).await.unwrap();
    assert_eq!(told(&mut events).await, (true, Some(named("One"))));
    assert_eq!(only(&dev).await.in_game, Some(named("One")));

    clock.advance_ms(5000);
    let stopped = presence(&other, &clock, None);
    over(&dev, "t1", &stopped).await.unwrap();
    assert_eq!(told(&mut events).await, (true, None));

    clock.advance_ms(5000);
    let again = presence(&other, &clock, Some("Two"));
    over(&dev, "t1", &again).await.unwrap();
    assert_eq!(told(&mut events).await, (true, Some(named("Two"))));
    // No refresh came: the game is not claimed any more, the connection still is.
    clock.advance_ms(20 * 60 * 1000);
    assert_eq!(told(&mut events).await, (true, None));
    assert_eq!(only(&dev).await.in_game, None);
    dev.engine.shutdown().await;
}
