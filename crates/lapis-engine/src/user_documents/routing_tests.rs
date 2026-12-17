//! Three engines over a `FakeLink`: two devices of one user and a friend. What is sent goes
//! only where its audience says, and a private run reaches the friend as `online`.

use lapis_domain::{PresencePayload, PresenceState, UserId};

use crate::test_support::request;
use crate::user_documents::link_tests::Switches;
use crate::user_documents::link_tests::{FakeLink, first_publication, seed_game};
use crate::user_documents::presence_build::publish_presence;
use crate::user_documents::publisher::Sent;
use crate::user_documents::sink::Audience;
use crate::user_identity::test_support::{Dev, PASSPHRASE, exchange};
use crate::{IdentityState, LapisEngine};

async fn user_of(engine: &LapisEngine) -> UserId {
    match engine.identity().await.unwrap() {
        IdentityState::Ready { user_id, .. } => user_id,
        IdentityState::None => panic!("no identity"),
    }
}

/// A1 and A2 of one user, A2 with a game, and a friend F, on one link.
async fn three() -> (
    Dev,
    Dev,
    Dev,
    std::sync::Arc<FakeLink>,
    [usize; 3],
    uuid::Uuid,
) {
    let a1 = Dev::new().await;
    a1.engine.create_identity().await.unwrap();
    let kit = a1
        .engine
        .export_recovery_kit(PASSPHRASE.into())
        .await
        .unwrap();
    let mut game = None;
    let a2 = Dev::seeded(|bed| {
        game = Some(seed_game(bed, 100, "providera:100", "Example Game", 60, 3));
    })
    .await;
    a2.engine
        .restore_identity(kit.text, PASSPHRASE.into())
        .await
        .unwrap();
    exchange(&a1.engine, &a2.engine).await;
    let friend = Dev::new().await;
    friend.engine.create_identity().await.unwrap();
    let link = FakeLink::new();
    let ports = [
        link.attach(&a1.engine).await,
        link.attach(&a2.engine).await,
        link.attach(&friend.engine).await,
    ];
    link.befriend(&user_of(&a1.engine).await, &user_of(&friend.engine).await);
    let own = crate::user_identity::api::require_ready(&a1.engine.shared()).unwrap();
    super::friend_helpers_tests::register(&friend, &own.user_id, &own.public_key);
    for dev in [&a1, &a2, &friend] {
        first_publication(&dev.engine).await;
    }
    // What the three said while they started is not what is looked at.
    link.pump().await;
    (a1, a2, friend, link, ports, game.unwrap())
}

fn presence_at(link: &FakeLink, port: usize) -> Vec<PresencePayload> {
    link.envelopes(port, "presence")
        .iter()
        .map(|e| serde_json::from_slice(&e.payload_bytes().unwrap()).unwrap())
        .collect()
}

#[tokio::test]
async fn a_private_run_on_one_device_reaches_the_friend_as_online_with_no_game() {
    let (_a1, a2, _friend, link, [_, _, f], game) = three().await;
    let mut private = request(game);
    private.attributes.insert("private".into(), "true".into());
    a2.engine.launch(private).await.unwrap();
    let before = presence_at(&link, f).len();
    assert_eq!(
        publish_presence(&a2.engine.shared(), true).unwrap(),
        Sent::Out
    );
    link.pump().await;
    let got = presence_at(&link, f);
    assert_eq!(got.len(), before + 1, "within one publication");
    let newest = got.last().unwrap();
    assert_eq!(newest.state, PresenceState::Online);
    assert!(newest.game.is_none());
    assert!(!serde_json::to_string(newest).unwrap().contains("providera"));
}

#[tokio::test]
async fn each_kind_goes_only_to_its_audience() {
    let (a1, a2, _friend, link, [one, two, f], _game) = three().await;
    publish_presence(&a1.engine.shared(), true).unwrap();
    publish_presence(&a2.engine.shared(), true).unwrap();
    link.pump().await;

    assert!(link.sent_count(&Audience::Friends, "presence") >= 2);
    assert!(link.sent_count(&Audience::OwnDevices, "ownPresence") >= 2);
    for (audience, kind) in link.sent_kinds() {
        match kind.as_str() {
            "ownPresence" => assert_eq!(audience, Audience::OwnDevices),
            "presence" | "stats" | "profile" | "avatarChunk" => {
                assert_eq!(audience, Audience::Friends, "{kind}");
            }
            other => panic!("a kind that is never sent: {other}"),
        }
    }
    // The friend was given documents, never an own-device message; the own devices got
    // nothing of the friends' audience.
    let friend_kinds: Vec<String> = link
        .received(f)
        .iter()
        .map(|bytes| match lapis_domain::parse_wire(bytes).unwrap() {
            lapis_domain::Wire::Envelope(e) => e.kind,
            _ => "wrapper".to_owned(),
        })
        .collect();
    assert!(!friend_kinds.is_empty());
    assert!(
        friend_kinds
            .iter()
            .all(|k| matches!(k.as_str(), "presence" | "stats" | "profile" | "avatarChunk")),
        "{friend_kinds:?}"
    );
    assert!(link.envelopes(one, "presence").is_empty());
    assert!(link.envelopes(two, "presence").is_empty());
    assert!(!link.envelopes(one, "ownPresence").is_empty());
    assert!(!link.envelopes(two, "ownPresence").is_empty());
    assert!(link.envelopes(f, "ownPresence").is_empty());
}

#[tokio::test]
async fn going_offline_publishes_nothing() {
    let (a1, a2, _friend, link, _ports, _game) = three().await;
    let before = link.sent_kinds().len();
    a1.engine.shutdown().await;
    a2.engine.shutdown().await;
    link.pump().await;
    assert_eq!(link.sent_kinds().len(), before);
}

fn versions(link: &FakeLink, port: usize) -> Vec<String> {
    link.envelopes(port, "ownPresence")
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
    let (a1, _a2, _friend, link, [_, two, _], _game) = three().await;
    let sender = a1.engine.shared();
    let base = versions(&link, two).len();
    let off = Switches::default();

    link.set_switches(Switches { drop: true, ..off });
    publish_presence(&sender, true).unwrap();
    assert!(!link.pump().await);
    assert_eq!(versions(&link, two).len(), base);

    link.set_switches(Switches {
        duplicate: true,
        ..off
    });
    publish_presence(&sender, true).unwrap();
    assert!(link.pump().await);
    let seen = versions(&link, two);
    assert_eq!(seen.len(), base + 2);
    assert_eq!(seen[base], seen[base + 1]);

    link.set_switches(Switches { hold: true, ..off });
    publish_presence(&sender, true).unwrap();
    assert!(!link.pump().await);
    assert_eq!(versions(&link, two).len(), base + 2);
    link.set_switches(Switches {
        reverse: true,
        ..off
    });
    publish_presence(&sender, true).unwrap();
    assert!(link.pump().await);
    let seen = versions(&link, two);
    assert_eq!(seen.len(), base + 4);
    // The held one was made first and arrives last.
    assert!(seen[base + 2] > seen[base + 3]);
}

#[tokio::test]
async fn the_friend_caches_an_online_presence_and_no_other_kind() {
    let (a1, a2, friend, link, _, game) = three().await;
    let a = user_of(&a1.engine).await;
    let mut private = request(game);
    private.attributes.insert("private".into(), "true".into());
    a2.engine.launch(private).await.unwrap();
    publish_presence(&a2.engine.shared(), true).unwrap();
    while link.pump().await {}

    let found = friend.engine.friend_documents(a.as_str()).await.unwrap();
    let presence = found.presence.unwrap();
    assert_eq!(presence.state, Some(PresenceState::Online));
    assert_eq!(presence.game, None);
    let store = friend.engine.shared().store.clone();
    let cached = store.documents_of(&a).unwrap();
    let known = ["profile", "presence", "stats", "revokedTokens"];
    assert!(cached.iter().all(|row| known.contains(&row.kind.as_str())));
    for (audience, kind) in link.sent_kinds() {
        match kind.as_str() {
            "presence" => assert_eq!(audience, Audience::Friends),
            "ownPresence" => assert_eq!(audience, Audience::OwnDevices),
            _ => {}
        }
    }

    // Going offline publishes nothing: no offline document ever exists.
    let sent = link.sent_kinds().len();
    a1.engine.shutdown().await;
    a2.engine.shutdown().await;
    assert_eq!(link.sent_kinds().len(), sent);
}
