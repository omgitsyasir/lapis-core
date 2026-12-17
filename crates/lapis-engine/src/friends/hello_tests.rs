//! Two users becoming friends and parting, end to end over the fake transport.

use lapis_domain::FriendState;

use super::net_tests::{Side, hand, invite, kind_of, pump};
use super::support_tests::{drain, record, tid, view};
use crate::user_documents::ProfileInput;
use crate::user_documents::sink::Audience;
use crate::user_identity::keys::verify_envelope;
use crate::user_identity::test_support::TestClock;
use crate::{EngineEvent, FriendChange};

async fn pair_of_users() -> (Side, Side) {
    let clock = TestClock::new();
    let a = Side::new("ta", &clock).await;
    let b = Side::new("tb", &clock).await;
    (a, b)
}

fn profile(name: &str) -> ProfileInput {
    ProfileInput {
        display_name: name.to_owned(),
        ..ProfileInput::default()
    }
}

#[tokio::test]
async fn an_invite_makes_both_users_friends_with_profile_and_token() {
    let (a, b) = pair_of_users().await;
    a.dev.engine.set_profile(profile("Ada")).await.unwrap();
    b.dev.engine.set_profile(profile("Bo")).await.unwrap();
    a.take().await;
    b.take().await;
    let mut at_a = a.dev.engine.subscribe();
    let mut at_b = b.dev.engine.subscribe();

    invite(&a, &b).await;
    let asked = record(&b.dev, &a.user()).unwrap();
    assert_eq!(asked.state, FriendState::Outgoing);
    assert_eq!(asked.pair_transport, Some(tid("ta")));
    pump(&a, &b).await;

    assert!(a.dev.engine.invites().await.unwrap().is_empty(), "used");
    for (side, other, name) in [(&a, &b, "Bo"), (&b, &a, "Ada")] {
        let friends = side.dev.engine.friends().await.unwrap();
        assert_eq!(friends.len(), 1);
        assert_eq!(friends[0].state, FriendState::Friend);
        assert_eq!(friends[0].display_name.as_deref(), Some(name));
        assert_eq!(friends[0].devices[0].transport_ids, [tid(other.name)]);
        let held = record(&side.dev, &other.user()).unwrap();
        let token = held.token_from_them.unwrap();
        verify_envelope(&token, &view(&other.dev).public_key).unwrap();
    }
    for events in [&mut at_a, &mut at_b] {
        let seen = drain(events);
        let friend = |e: &EngineEvent| {
            matches!(
                e,
                EngineEvent::FriendChanged {
                    state: FriendChange::Friend,
                    ..
                }
            )
        };
        assert!(seen.iter().any(friend));
        let asked = |e: &EngineEvent| matches!(e, EngineEvent::FriendRequestReceived { .. });
        assert!(!seen.iter().any(asked));
    }
}

#[tokio::test]
async fn a_removal_is_local_and_forgets_the_peer_once() {
    let (a, b) = pair_of_users().await;
    invite(&a, &b).await;
    pump(&a, &b).await;

    a.dev.engine.remove_friend(b.user().as_str()).await.unwrap();
    let carried = pump(&a, &b).await;

    assert_eq!(record(&a.dev, &b.user()), None);
    assert_eq!(*a.port.forgotten.lock().unwrap(), ["tb"]);
    assert!(carried.iter().all(|c| c.kind != "friendRemove"));
    // They are not told: their record stands until they remove it themselves.
    assert!(record(&b.dev, &a.user()).is_some());
}

#[tokio::test]
async fn f2_7_the_acceptor_sends_its_publication_only_after_the_answer() {
    let (a, b) = pair_of_users().await;
    b.dev.engine.set_profile(profile("Bo")).await.unwrap();
    b.take().await;
    invite(&a, &b).await;
    let to_a = Audience::User(a.user());

    let first = b.take().await;
    let kinds: Vec<String> = first
        .iter()
        .filter(|o| o.audience == to_a)
        .map(|o| kind_of(&o.message))
        .collect();
    assert_eq!(kinds, ["hello"], "the transport is not proven yet");
    for out in first {
        hand(&b, &a, out).await;
    }
    let answer = a.take().await;
    assert!(b.take().await.iter().all(|o| o.audience != to_a));
    for out in answer {
        hand(&a, &b, out).await;
    }
    let after: Vec<String> = b
        .take()
        .await
        .iter()
        .filter(|o| o.audience == to_a)
        .map(|o| kind_of(&o.message))
        .collect();
    assert_eq!(after[0], "profile");
}
