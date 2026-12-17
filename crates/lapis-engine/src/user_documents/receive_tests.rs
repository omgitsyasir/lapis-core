//! The pipeline: what arrives from a friend and is stored, and what is refused.

use lapis_domain::{KIND_PRESENCE, KIND_PROFILE, KIND_STATS, encode_forward};
use serde_json::{Value, json};

use super::friend_helpers_tests::{Friend, code, deliver, drain, reader, register};
use super::link_tests::{FakeLink, first_publication};
use super::peers::{Peer, forget_peer};
use super::receive::{Received, receive};
use crate::user_identity::test_support::Dev;
use crate::{EngineEvent, IdentityState, ProfileInput};

fn user(state: IdentityState) -> lapis_domain::UserId {
    match state {
        IdentityState::Ready { user_id, .. } => user_id,
        IdentityState::None => panic!("no identity"),
    }
}

#[tokio::test]
async fn round_trip() {
    let (x, y) = (Dev::new().await, Dev::new().await);
    let x_id = user(x.engine.create_identity().await.unwrap());
    let y_id = user(y.engine.create_identity().await.unwrap());
    let key = x.engine.shared();
    let view = crate::user_identity::api::require_ready(&key).unwrap();
    register(&y, &x_id, &view.public_key);
    let link = FakeLink::new();
    link.attach(&x.engine).await;
    link.attach(&y.engine).await;
    link.befriend(&x_id, &y_id);
    first_publication(&x.engine).await;
    let mut events = y.engine.subscribe();

    let input = ProfileInput {
        display_name: "Ada".into(),
        ..ProfileInput::default()
    };
    x.engine.set_profile(input).await.unwrap();
    let avatar = super::friend_helpers_tests::png(100);
    let set = x.engine.set_avatar(avatar.clone()).await.unwrap();
    // The presence and stats were published before the transport was there: a hello
    // carries them.
    let sender = x.engine.shared();
    for message in super::outbound::current_publication(&sender) {
        sender.documents.send(message);
    }
    while link.pump().await {}

    let found = y.engine.friend_documents(x_id.as_str()).await.unwrap();
    let profile = found.profile.unwrap();
    assert_eq!(profile.display_name, "Ada");
    assert_eq!(profile.avatar_hash.as_deref(), Some(set.hash.as_str()));
    assert!(found.presence.unwrap().state.is_some());
    assert!(found.stats.is_some());
    assert!(found.updated_at_ms.is_some());
    assert!(!found.via_relay);
    assert_eq!(y.engine.avatar(&set.hash).await.unwrap(), avatar);
    let changed: Vec<String> = drain(&mut events)
        .into_iter()
        .filter_map(|event| match event {
            EngineEvent::FriendDocumentsChanged { user_id, kinds } if user_id == x_id => {
                Some(kinds)
            }
            _ => None,
        })
        .flatten()
        .collect();
    for kind in ["profile", "avatar", "presence", "stats"] {
        assert!(changed.iter().any(|k| k == kind), "{kind}: {changed:?}");
    }

    let stranger = Friend::new(&crate::user_identity::test_support::TestClock::new());
    let unknown = y.engine.friend_documents(stranger.id.as_str()).await;
    assert_eq!(unknown.unwrap_err().code, "friends.unknown");
    let garbled = y.engine.friend_documents("nobody").await;
    assert_eq!(garbled.unwrap_err().code, "friends.unknown");
    assert!(forget_peer(&y.engine.shared(), &x_id).unwrap());
    let gone = y.engine.friend_documents(x_id.as_str()).await;
    assert_eq!(gone.unwrap_err().code, "friends.unknown");
    assert_eq!(
        y.engine.avatar(&set.hash).await.unwrap_err().code,
        "avatar.unknown"
    );

    let fresh = Dev::new().await;
    let none = fresh.engine.friend_documents(x_id.as_str()).await;
    assert_eq!(none.unwrap_err().code, "identity.none");
    let accept = fresh
        .engine
        .accept_rotation(x_id.as_str(), x_id.as_str())
        .await;
    assert_eq!(accept.unwrap_err().code, "identity.none");
    let received = receive(&fresh.engine.shared(), Peer::default(), b"{}").await;
    assert_eq!(code(received).0, "identity.none");
}

/// Sends a minute after the last one, so that the rate limit is not what answers.
async fn later(
    at: &Dev,
    friend: &Friend,
    build: impl FnOnce(&Friend) -> Vec<u8>,
) -> Result<Received, super::codes::DocumentError> {
    friend.clock.advance_ms(61_000);
    let bytes = build(friend);
    friend.send(at, &bytes).await
}

fn profile_at(friend: &Friend, issued_ahead: i64, wall_ahead: i64) -> Vec<u8> {
    let wall = u64::try_from(friend.clock.now_ms() + wall_ahead).unwrap();
    let payload = json!({
        "version": lapis_domain::Hlc::new(wall, 0).to_string(),
        "issuedAtMs": friend.clock.now_ms() + issued_ahead,
        "displayName": "Ada",
    });
    friend.wire(KIND_PROFILE, &serde_json::to_vec(&payload).unwrap())
}

#[tokio::test]
async fn refusals() {
    let (dev, clock) = reader().await;
    let friend = Friend::known(&dev, &clock);

    let mut forged = friend.sign(KIND_PROFILE, br#"{"a":1}"#);
    forged.payload = friend.sign(KIND_PROFILE, br#"{"a":2}"#).payload;
    let forged = serde_json::to_vec(&forged).unwrap();
    let refused = code(friend.send(&dev, &forged).await);
    assert_eq!(refused.0, "document.badSignature");

    let stranger = Friend::new(&clock);
    let unknown = stranger.send(&dev, &stranger.profile("Eve")).await.unwrap();
    assert!(matches!(unknown, Received::Unhandled { .. }));
    let store = &dev.engine.shared().store;
    assert!(store.document(&stranger.id, "profile").unwrap().is_none());

    let older = profile_at(&friend, 0, -1000);
    let newer = friend.profile("Ada");
    let stored = friend.send(&dev, &newer).await.unwrap();
    assert_eq!(stored, Received::stored("profile"));
    let mut events = dev.engine.subscribe();
    assert_eq!(code(friend.send(&dev, &newer).await).0, "document.stale");
    assert_eq!(code(friend.send(&dev, &older).await).0, "document.stale");
    let fired = drain(&mut events)
        .into_iter()
        .any(|e| matches!(e, EngineEvent::FriendDocumentsChanged { .. }));
    assert!(!fired);

    let ahead = later(&dev, &friend, |f| profile_at(f, 600_001, 0)).await;
    let ahead = code(ahead);
    assert_eq!(ahead.0, "document.invalid");
    assert_eq!(ahead.1, json!({"paths": ["/issuedAtMs"]}));
    later(&dev, &friend, |f| profile_at(f, 600_000, 1))
        .await
        .unwrap();
    let pinned = code(later(&dev, &friend, |f| profile_at(f, 0, 600_001)).await);
    assert_eq!(pinned.1, json!({"paths": ["/version"]}));

    // Trailing white space is valid JSON: the size alone decides.
    friend.clock.advance_ms(700_000);
    let mut sized = friend.profile("Ada");
    sized.resize(34_817, b' ');
    assert_eq!(code(friend.send(&dev, &sized).await).0, "document.tooLarge");
    sized.truncate(34_816);
    friend.send(&dev, &sized).await.unwrap();
    let huge = vec![b' '; 47_105];
    assert_eq!(code(friend.send(&dev, &huge).await).0, "document.tooLarge");
    let junk = code(friend.send(&dev, b"not json").await);
    assert_eq!(junk.0, "document.invalid");

    friend.clock.advance_ms(61_000);
    let extra = friend.doc(
        KIND_PROFILE,
        json!({"displayName": "Ada", "extra": "unlisted"}),
    );
    friend.send(&dev, &extra).await.unwrap();
    let row = store.document(&friend.id, "profile").unwrap().unwrap();
    assert!(row.doc.get("extra").is_none());
    let original: Value = serde_json::from_slice(&extra).unwrap();
    let kept: Value = serde_json::from_str(row.envelope.as_deref().unwrap()).unwrap();
    assert_eq!(kept, original);

    let bidi = later(&dev, &friend, |f| f.profile("A\u{202E}da")).await;
    assert_eq!(code(bidi).1, json!({"paths": ["/displayName"]}));
    let held = store.document(&friend.id, "profile").unwrap().unwrap();
    assert_eq!(held.version, row.version);

    let game = |id: usize| json!({"canonicalId": format!("p:{id}"), "name": "G", "seconds": 1});
    let games: Vec<Value> = (0..201).map(game).collect();
    let many = json!({"totalSeconds": 1, "games": games, "recent": []});
    let stats = later(&dev, &friend, |f| f.doc(KIND_STATS, many)).await;
    assert_eq!(code(stats).1, json!({"paths": ["/games"]}));
    let rare = json!({"id": "a", "name": "A", "percent": 1.0});
    let mut six = game(1);
    six["rare"] = json!(vec![rare; 6]);
    let six = json!({"totalSeconds": 1, "games": [six], "recent": []});
    let rare = later(&dev, &friend, |f| f.doc(KIND_STATS, six)).await;
    assert_eq!(code(rare).1, json!({"paths": ["/games/0/rare"]}));
    let devices = vec![json!({"state": "online"}); 33];
    let crowd = json!({"state": "online", "lastSeenMs": 1, "devices": devices});
    let presence = later(&dev, &friend, |f| f.doc(KIND_PRESENCE, crowd)).await;
    assert_eq!(code(presence).1, json!({"paths": ["/devices"]}));
    assert_eq!(store.documents_of(&friend.id).unwrap().len(), 1);
}

#[tokio::test]
async fn only_an_own_device_may_ask_for_a_forward_and_other_kinds_are_left_alone() {
    let (dev, clock) = reader().await;
    let friend = Friend::known(&dev, &clock);
    let own = dev.engine.shared();
    let own_id = crate::user_identity::api::require_ready(&own)
        .unwrap()
        .user_id;
    let wire = encode_forward(&friend.id, b"inner").unwrap();

    let by_friend = friend.send(&dev, &wire).await.unwrap();
    assert!(matches!(by_friend, Received::Unhandled { .. }));
    let by_own = deliver(&dev, &own_id, &wire).await.unwrap();
    let expected = Received::Forwarded {
        to: friend.id.clone(),
        message: b"inner".to_vec(),
    };
    assert_eq!(by_own, expected);
    let hello = friend.wire("hello", b"{}");
    let hello = friend.send(&dev, &hello).await.unwrap();
    let left = Received::Unhandled {
        kind: "hello".into(),
    };
    assert_eq!(hello, left);
}
