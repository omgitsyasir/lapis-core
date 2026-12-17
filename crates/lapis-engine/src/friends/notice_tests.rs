//! The friend notices of IPC 1.4, as a connected game receives them.

use std::sync::Arc;
use std::time::Duration;

use lapis_domain::{FriendField, FriendState, GameRef, KIND_PROFILE, UserId};
use lapis_rpc::{
    Admitted, ClientMessage, HandlerFuture, Notification, Refusal, Reply, RunHandler, Token, bind,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::FriendChange;
use super::contact::peer_seen;
use super::settings::FriendSettingsInput;
use super::support_tests::{Other, tid};
use crate::ipc_friends::FriendNotices;
use crate::test_ipc::{Client, Rig, Told};
use crate::test_support::until;
use crate::{EngineEvent, LapisEngine};

/// A game with a connected client, and an engine with an identity.
async fn running() -> (Rig, LapisEngine, Uuid, Client) {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    let engine = rig.open().await;
    engine.create_identity().await.unwrap();
    let run = rig.launch(&engine, game).await;
    let client = Client::hello(&run).await;
    (rig, engine, game, client)
}

/// Another user with a record in `state`, one transport of their own.
fn someone(engine: &LapisEngine, state: FriendState, transport: &str) -> Other {
    let other = Other::new();
    other.add_to(engine, state, &[("phone", &[transport])]);
    other
}

fn presence(engine: &LapisEngine, user: &UserId, online: bool, game: Option<&str>) {
    let in_game = game.map(|name| GameRef {
        canonical_id: format!("providera:{name}"),
        name: name.to_owned(),
    });
    engine.shared().publish(EngineEvent::FriendPresenceChanged {
        user_id: user.clone(),
        online,
        in_game,
    });
}

fn request(engine: &LapisEngine, user: &UserId) {
    engine.shared().publish(EngineEvent::FriendRequestReceived {
        user_id: user.clone(),
        display_name: None,
    });
}

/// The next line the game reads.
async fn next(client: &mut Client) -> Value {
    client.receive().await.expect("closed")
}

/// The params of the next line, which must be a notice of `method`.
async fn notice(client: &mut Client, method: &str) -> Value {
    let mut line = next(client).await;
    assert_eq!(line["method"], method, "{line}");
    line["params"].take()
}

/// Returns once the engine has dealt with everything published before: the game reads
/// `suspended` next, so no friend notice was sent meanwhile.
async fn nothing_until_here(engine: &LapisEngine, game: Uuid, client: &mut Client) {
    engine.suspend_game(game).await.unwrap();
    notice(client, "suspended").await;
    engine.resume_game(game).await.unwrap();
    notice(client, "resumed").await;
}

#[tokio::test]
async fn a_game_is_told_of_a_friend_at_once_and_of_the_newest_within_a_second() {
    let (_rig, engine, game, mut client) = running().await;
    let early = someone(&engine, FriendState::Friend, "t1");
    let friend = someone(&engine, FriendState::Friend, "t2");
    // A nickname another client synced, with what a display name may not hold.
    let nickname = json!("\u{202E}B\u{7}o");
    let change = [(FriendField::Nickname, Some(nickname))];
    let store = &engine.shared().store;
    store.write_friend_fields(&friend.id, &change).unwrap();
    let mut events = engine.subscribe();
    let came = |e: &EngineEvent| matches!(e, EngineEvent::FriendPresenceChanged { .. });

    peer_seen(&engine.shared(), tid("t1"), true).await;
    until(&mut events, came).await;
    let told = notice(&mut client, "friendPresenceChanged").await;
    assert_eq!(told["userId"], json!(early.id));
    tokio::time::sleep(Duration::from_millis(1100)).await;

    let before_first = std::time::Instant::now();
    peer_seen(&engine.shared(), tid("t2"), true).await;
    let told = notice(&mut client, "friendPresenceChanged").await;
    let expected = json!({"userId": friend.id, "displayName": "Bo", "online": true});
    assert_eq!(told, expected);

    // Two games within the second: one notice, of the newer one, cleaned and cut.
    let long = format!("\u{2066}Two\n{}é tail", "x".repeat(60));
    presence(&engine, &friend.id, true, Some("One"));
    presence(&engine, &friend.id, true, Some(&long));
    let told = notice(&mut client, "friendPresenceChanged").await;
    let name = format!("Two{}", "x".repeat(60));
    assert_eq!(told["inGame"], json!({"name": name}));
    assert!(before_first.elapsed() >= Duration::from_secs(1));

    // The same game again, and going offline, are not told. A friend already online is told
    // of again when a game starts.
    presence(&engine, &friend.id, true, Some(&long));
    presence(&engine, &friend.id, false, None);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    presence(&engine, &early.id, true, Some("Three"));
    let told = notice(&mut client, "friendPresenceChanged").await;
    assert_eq!(told["userId"], json!(early.id));
    assert_eq!(told["displayName"], early.id.fingerprint());
    assert_eq!(told["inGame"]["name"], "Three");

    // A game that ends while its notice waits: one who came online is still told, without
    // it; one who only changed game is not told at all.
    presence(&engine, &early.id, true, Some("Four"));
    presence(&engine, &friend.id, true, Some("Five"));
    presence(&engine, &early.id, true, None);
    presence(&engine, &friend.id, true, None);
    let told = notice(&mut client, "friendPresenceChanged").await;
    assert_eq!(told["userId"], json!(friend.id));
    assert_eq!(told.get("inGame"), None, "{told}");
    tokio::time::sleep(Duration::from_millis(1100)).await;
    nothing_until_here(&engine, game, &mut client).await;
    engine.shutdown().await;
}

#[tokio::test]
async fn toasts_in_game_turned_off_send_nothing() {
    let (_rig, engine, game, mut client) = running().await;
    let friend = someone(&engine, FriendState::Friend, "t1");
    let second = someone(&engine, FriendState::Friend, "t2");
    let asker = someone(&engine, FriendState::Incoming, "t3");
    assert!(engine.friend_settings().await.unwrap().toasts_in_game);
    let off = FriendSettingsInput {
        toasts_in_game: Some(false),
    };
    assert!(
        !engine
            .set_friend_settings(off)
            .await
            .unwrap()
            .toasts_in_game
    );
    let kept = engine.set_friend_settings(FriendSettingsInput::default());
    assert!(!kept.await.unwrap().toasts_in_game);

    presence(&engine, &friend.id, true, None);
    request(&engine, &asker.id);
    nothing_until_here(&engine, game, &mut client).await;

    let on = FriendSettingsInput {
        toasts_in_game: Some(true),
    };
    engine.set_friend_settings(on).await.unwrap();
    presence(&engine, &second.id, true, None);
    let told = notice(&mut client, "friendPresenceChanged").await;
    assert_eq!(told["userId"], json!(second.id));
    engine.shutdown().await;
}

#[tokio::test]
async fn a_request_names_no_user_id_and_only_friends_are_ever_online() {
    let (_rig, engine, game, mut client) = running().await;
    let asker = someone(&engine, FriendState::Incoming, "t1");
    let nameless = someone(&engine, FriendState::Incoming, "t2");
    let blocked = someone(&engine, FriendState::Blocked, "t3");
    let friend = someone(&engine, FriendState::Friend, "t4");
    let profile = json!({
        "version": "0000000000000002-000000",
        "issuedAtMs": chrono::Utc::now().timestamp_millis(),
        "displayName": "Ada",
        "statusText": "",
        "storeIds": [],
        "relay": {"profile": false, "stats": false},
    });
    let bytes = asker.wire(KIND_PROFILE, &serde_json::to_vec(&profile).unwrap());
    let peer = crate::user_documents::peers::Peer {
        user_id: Some(asker.id.clone()),
        device_id: None,
    };
    let inner = engine.shared();
    crate::user_documents::receive::receive(&inner, peer, &bytes)
        .await
        .unwrap();

    presence(&engine, &asker.id, true, None);
    presence(&engine, &blocked.id, true, Some("Game"));
    nothing_until_here(&engine, game, &mut client).await;

    request(&engine, &asker.id);
    let told = notice(&mut client, "friendRequestReceived").await;
    assert_eq!(told, json!({"displayName": "Ada"}));

    // One a second: the next waits, and is dropped when the request is gone by then.
    request(&engine, &nameless.id);
    engine.shared().publish(EngineEvent::FriendChanged {
        user_id: nameless.id.clone(),
        state: FriendChange::None,
    });
    tokio::time::sleep(Duration::from_millis(1100)).await;
    nothing_until_here(&engine, game, &mut client).await;
    request(&engine, &nameless.id);
    let told = notice(&mut client, "friendRequestReceived").await;
    assert_eq!(told, json!({}));

    presence(&engine, &friend.id, true, None);
    let told = notice(&mut client, "friendPresenceChanged").await;
    assert_eq!(told["userId"], json!(friend.id));
    engine.shutdown().await;
}

/// A host that admits any token: its runs are none the launcher knows.
#[derive(Debug)]
struct Anyone;

impl RunHandler for Anyone {
    fn hello<'a>(&'a self, _: &'a Token) -> HandlerFuture<'a, Option<Admitted>> {
        Box::pin(async {
            Some(Admitted {
                game_id: Uuid::nil(),
                platform: None,
            })
        })
    }

    fn handle<'a>(
        &'a self,
        _: Uuid,
        _: &'a Token,
        _: ClientMessage,
    ) -> HandlerFuture<'a, Result<Reply, Refusal>> {
        Box::pin(async { Ok(Reply::Empty) })
    }
}

/// The post-exit window: the connection is still open and the run's token is gone.
#[tokio::test]
async fn a_connection_whose_run_has_exited_is_told_nothing_of_friends() {
    let rig = Rig::new();
    let engine = rig.open().await;
    engine.create_identity().await.unwrap();
    let friend = someone(&engine, FriendState::Friend, "t1");
    let bound = bind(&Uuid::new_v4().simple().to_string()).await.unwrap();
    let endpoint = bound.endpoint().to_owned();
    let server = Arc::new(bound.serve(Arc::new(Anyone)));
    let token = "exited".to_owned();
    let mut client = Client::hello(&Told { endpoint, token }).await;

    let inner = Arc::downgrade(&engine.shared());
    let mut notices = FriendNotices::new(Arc::clone(&server), inner);
    notices.presence(friend.id.clone(), true, None).await;

    server.notify(&Token::new("exited"), &Notification::Suspended);
    notice(&mut client, "suspended").await;
    server.shutdown().await;
    engine.shutdown().await;
}
