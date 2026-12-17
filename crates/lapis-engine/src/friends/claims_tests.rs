//! Whose claim of a transport keeps a departed user's peer.

use lapis_domain::{FriendField, FriendState};
use serde_json::json;

use super::net_tests::Side;
use super::support_tests::{Other, tid};
use crate::test_remote::settle;
use crate::user_identity::test_support::TestClock;

/// Known at `side` in `state`, naming `transport` in the device list.
fn claiming(side: &Side, state: FriendState, transport: &str) -> Other {
    let other = Other::new();
    other.add(&side.dev, state, &[("d", &[transport])]);
    other
}

fn paired_with(side: &Side, other: &Other, transport: &str) {
    let store = &side.dev.engine.shared().store;
    let change = [(FriendField::PairTransport, Some(json!(tid(transport))))];
    store.write_friend_fields(&other.id, &change).unwrap();
}

/// Takes what was forgotten since the last call.
async fn forgotten(side: &Side) -> Vec<String> {
    settle().await;
    std::mem::take(&mut *side.port.forgotten.lock().unwrap())
}

#[tokio::test]
async fn a_claim_of_a_request_or_a_blocked_user_does_not_keep_a_peer() {
    let clock = TestClock::new();
    let a = Side::new("ta", &clock).await;
    let removed = claiming(&a, FriendState::Friend, "t1");
    let blocked = claiming(&a, FriendState::Friend, "t2");
    claiming(&a, FriendState::Incoming, "t1");
    claiming(&a, FriendState::Incoming, "t2");
    claiming(&a, FriendState::Blocked, "t1");
    claiming(&a, FriendState::Blocked, "t2");

    let engine = &a.dev.engine;
    engine.remove_friend(removed.id.as_str()).await.unwrap();
    assert_eq!(forgotten(&a).await, ["t1"]);
    engine.block(blocked.id.as_str()).await.unwrap();
    assert_eq!(forgotten(&a).await, ["t2"]);

    let kept = claiming(&a, FriendState::Friend, "t3");
    let other = claiming(&a, FriendState::Friend, "t4");
    claiming(&a, FriendState::Friend, "t3");
    claiming(&a, FriendState::Outgoing, "t4");
    engine.remove_friend(kept.id.as_str()).await.unwrap();
    engine.block(other.id.as_str()).await.unwrap();
    assert!(forgotten(&a).await.is_empty());
}

#[tokio::test]
async fn a_removed_records_pairing_is_forgotten_whoever_claims_it() {
    let clock = TestClock::new();
    let a = Side::new("ta", &clock).await;
    let removed = claiming(&a, FriendState::Friend, "t1");
    paired_with(&a, &removed, "tp");
    claiming(&a, FriendState::Friend, "t1");
    claiming(&a, FriendState::Friend, "tp");

    let engine = &a.dev.engine;
    engine.remove_friend(removed.id.as_str()).await.unwrap();
    assert_eq!(forgotten(&a).await, ["tp"]);

    let own = claiming(&a, FriendState::Outgoing, "t2");
    paired_with(&a, &own, "ta");
    engine.block(own.id.as_str()).await.unwrap();
    assert_eq!(forgotten(&a).await, ["t2"]);
}
