//! Two engines over a `FakeLink`: a user and a friend. What is sent goes to friends only, and a
//! private run reaches the friend as `online`.

use lapis_domain::{PresencePayload, PresenceState, UserId};

use crate::test_support::request;
use crate::user_documents::link_tests::Switches;
use crate::user_documents::link_tests::{FakeLink, first_publication, seed_game};
use crate::user_documents::presence_build::publish_presence;
use crate::user_documents::publisher::Sent;
use crate::user_documents::sink::Audience;
use crate::user_identity::test_support::Dev;
use crate::{IdentityState, LapisEngine};

async fn user_of(engine: &LapisEngine) -> UserId {
    match engine.identity().await.unwrap() {
        IdentityState::Ready { user_id, .. } => user_id,
        IdentityState::None => panic!("no identity"),
    }
}

/// A with a game, and a friend F, on one link.
async fn two() -> (Dev, Dev, std::sync::Arc<FakeLink>, usize, uuid::Uuid) {
    let mut game = None;
    let a = Dev::seeded(|bed| {
        game = Some(seed_game(bed, 100, "providera:100", "Example Game", 60, 3));
    })
    .await;
    a.engine.create_identity().await.unwrap();
    let friend = Dev::new().await;
    friend.engine.create_identity().await.unwrap();
    let link = FakeLink::new();
    link.attach(&a.engine).await;
    let port = link.attach(&friend.engine).await;
    link.befriend(&user_of(&a.engine).await, &user_of(&friend.engine).await);
    let own = crate::user_identity::api::require_ready(&a.engine.shared()).unwrap();
    super::friend_helpers_tests::register(&friend, &own.user_id, &own.public_key);
    for dev in [&a, &friend] {
        first_publication(&dev.engine).await;
    }
    // What both said while they started is not what is looked at.
    link.pump().await;
    (a, friend, link, port, game.unwrap())
}

fn presence_at(link: &FakeLink, port: usize) -> Vec<PresencePayload> {
    link.envelopes(port, "presence")
        .iter()
        .map(|e| serde_json::from_slice(&e.payload_bytes().unwrap()).unwrap())
        .collect()
}

#[tokio::test]
async fn a_private_run_reaches_the_friend_as_online_with_no_game() {
    let (a, _friend, link, f, game) = two().await;
    let mut private = request(game);
    private.attributes.insert("private".into(), "true".into());
    a.engine.launch(private).await.unwrap();
    let before = presence_at(&link, f).len();
    assert_eq!(
        publish_presence(&a.engine.shared(), true).unwrap(),
        Sent::Out
    );
    link.pump().await;
    let got = presence_at(&link, f);
    assert!(got.len() > before, "within one publication");
    let newest = got.last().unwrap();
    assert_eq!(newest.state, PresenceState::Online);
    assert!(newest.game.is_none());
    assert!(!serde_json::to_string(newest).unwrap().contains("providera"));
}

#[tokio::test]
async fn what_is_published_goes_to_friends_only() {
    let (a, _friend, link, f, _game) = two().await;
    publish_presence(&a.engine.shared(), true).unwrap();
    link.pump().await;

    assert!(link.sent_count(&Audience::Friends, "presence") >= 1);
    for (audience, kind) in link.sent_kinds() {
        assert!(
            matches!(
                kind.as_str(),
                "presence" | "stats" | "profile" | "avatarChunk"
            ),
            "a kind that is never sent: {kind}"
        );
        assert_eq!(audience, Audience::Friends, "{kind}");
    }
    assert!(!link.received(f).is_empty());
}

#[tokio::test]
async fn going_offline_publishes_nothing() {
    let (a, _friend, link, _port, _game) = two().await;
    let before = link.sent_kinds().len();
    a.engine.shutdown().await;
    link.pump().await;
    assert_eq!(link.sent_kinds().len(), before);
}

fn versions(link: &FakeLink, port: usize) -> Vec<String> {
    link.envelopes(port, "presence")
        .iter()
        .map(|e| {
            let payload: serde_json::Value =
                serde_json::from_slice(&e.payload_bytes().unwrap()).unwrap();
            payload["version"].as_str().unwrap().to_owned()
        })
        .collect()
}

#[tokio::test]
async fn the_switches_drop_duplicate_hold_and_reverse() {
    let (a, _friend, link, port, _game) = two().await;
    let sender = a.engine.shared();
    let base = versions(&link, port).len();
    let off = Switches::default();

    link.set_switches(Switches { drop: true, ..off });
    publish_presence(&sender, true).unwrap();
    assert!(!link.pump().await);
    assert_eq!(versions(&link, port).len(), base);

    link.set_switches(Switches {
        duplicate: true,
        ..off
    });
    publish_presence(&sender, true).unwrap();
    assert!(link.pump().await);
    let seen = versions(&link, port);
    assert_eq!(seen.len(), base + 2);
    assert_eq!(seen[base], seen[base + 1]);

    link.set_switches(Switches { hold: true, ..off });
    publish_presence(&sender, true).unwrap();
    assert!(!link.pump().await);
    assert_eq!(versions(&link, port).len(), base + 2);
    link.set_switches(Switches {
        reverse: true,
        ..off
    });
    publish_presence(&sender, true).unwrap();
    assert!(link.pump().await);
    let seen = versions(&link, port);
    assert_eq!(seen.len(), base + 4);
    // The held one was made first and arrives last.
    assert!(seen[base + 2] > seen[base + 3]);
}

#[tokio::test]
async fn the_friend_caches_an_online_presence_and_no_other_kind() {
    let (a, friend, link, _, game) = two().await;
    let user = user_of(&a.engine).await;
    let mut private = request(game);
    private.attributes.insert("private".into(), "true".into());
    a.engine.launch(private).await.unwrap();
    publish_presence(&a.engine.shared(), true).unwrap();
    while link.pump().await {}

    let found = friend.engine.friend_documents(user.as_str()).await.unwrap();
    let presence = found.presence.unwrap();
    assert_eq!(presence.state, Some(PresenceState::Online));
    assert_eq!(presence.game, None);
    let store = friend.engine.shared().store.clone();
    let cached = store.documents_of(&user).unwrap();
    let known = ["profile", "presence", "stats", "revokedTokens"];
    assert!(cached.iter().all(|row| known.contains(&row.kind.as_str())));

    // Going offline publishes nothing: no offline document ever exists.
    let sent = link.sent_kinds().len();
    a.engine.shutdown().await;
    assert_eq!(link.sent_kinds().len(), sent);
}
