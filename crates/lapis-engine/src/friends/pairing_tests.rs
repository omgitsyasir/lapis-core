//! Pairing, a whole friendship and a departure over a fake `Service` sidecar.

use lapis_domain::{DeviceCertificate, FriendState, HelloPayload, SignedEnvelope, UserId};
use serde_json::{Value, json};

use super::inbound;
use super::invite_text::new_invite;
use super::mapping::peer_of;
use super::net_tests::{Side, kind_of};
use super::sidecar_tests::{calls, message_of, own_view, receive_from, rig, say_ids};
use super::support_tests::{Other, tid};
use crate::test_poll::eventually;
use crate::test_service::Reply;
use crate::user_documents::peers::Peer;
use crate::user_identity::test_support::TestClock;

#[tokio::test]
async fn a_pairing_takes_in_the_transport_ids_sent_before_its_answer() {
    let rig = rig().await;
    rig.sidecar.reply("friend.pairAccept", Reply::Silent);
    let other = Other::new();
    let now = chrono::Utc::now().timestamp_millis();
    let (_, invite) = new_invite(&other.id, 3600, now, "pp".to_owned()).unwrap();
    let engine = crate::LapisEngine::of(rig.engine.shared());
    let accepting = tokio::spawn(async move { engine.accept_invite(&invite.text).await });
    assert_eq!(
        calls(&rig, "friend.pairAccept", 1).await[0]["pairing"],
        "pp"
    );
    let asked = rig.sidecar.lines().into_iter();
    let id = asked
        .filter(|l| l["method"] == "friend.pairAccept")
        .map(|l| l["id"].clone())
        .next()
        .unwrap();

    // Both lines are read before anything waits for the answer.
    rig.sidecar
        .say("friend.transportIds", json!({ "ids": [tid("me")] }));
    let answer = json!({"jsonrpc": "2.0", "id": id, "result": {"transport": tid("them")}});
    rig.sidecar.send(false, &answer.to_string());

    assert_eq!(accepting.await.unwrap().unwrap(), other.id);
    let sent = calls(&rig, "friend.send", 1).await;
    let params = &sent[0];
    assert_eq!(params["userId"], json!(other.id));
    assert_eq!(params["transportIds"], json!([tid("them")]));
    assert_eq!(params["ttlSeconds"], 604_800);
    assert_eq!(params["scope"], "friend");
    assert_eq!(kind_of(&message_of(params)), "hello");
    let hello: SignedEnvelope = serde_json::from_slice(&message_of(&sent[0])).unwrap();
    let hello = HelloPayload::from_payload(&hello.payload_bytes().unwrap()).unwrap();
    let bytes = hello.certificate.payload_bytes().unwrap();
    let certificate = DeviceCertificate::from_payload(&bytes).unwrap();
    assert_eq!(certificate.transport_ids, [tid("me")]);
    rig.engine.shutdown().await;
}

#[tokio::test]
async fn a_refused_pairing_is_an_invalid_invite_and_other_errors_keep_their_code() {
    let rig = rig().await;
    let error = |code: &str| Reply::Error {
        code: -32000,
        message: "no".to_owned(),
        data: Some(json!({ "code": code, "retryable": true })),
    };
    rig.sidecar
        .reply("friend.pairAccept", error("friends.pair-rejected"));
    rig.sidecar
        .reply("friend.pairStart", error("friends.unavailable"));
    let other = Other::new();
    let now = chrono::Utc::now().timestamp_millis();
    let (_, invite) = new_invite(&other.id, 3600, now, "pp".to_owned()).unwrap();

    let rejected = rig.engine.accept_invite(&invite.text).await.unwrap_err();
    let failed = rig.engine.create_invite(3600).await.unwrap_err();

    assert_eq!(rejected.code, "invite.invalid");
    assert_eq!(failed.code, "friends.transportFailed");
    let data = json!({ "code": "friends.unavailable", "retryable": true });
    assert_eq!(failed.data, Some(data));
    rig.engine.shutdown().await;
}

#[tokio::test]
async fn two_users_become_friends_through_the_sidecar() {
    let a = rig().await;
    say_ids(&a, "a").await;
    let pairing = Reply::Result(json!({ "pairing": "pair:a" }));
    a.sidecar.reply("friend.pairStart", pairing);
    let b = Side::new("b", &TestClock::new()).await;
    let profile = crate::ProfileInput {
        display_name: "Bea".to_owned(),
        ..Default::default()
    };
    b.dev.engine.set_profile(profile).await.unwrap();
    b.take().await;
    let invite = a.engine.create_invite(3600).await.unwrap();
    let inviter: UserId = b.dev.engine.accept_invite(&invite.text).await.unwrap();
    assert_eq!(inviter, own_view(&a).user_id);

    for out in b.take().await {
        receive_from(&a, "b", &out.message);
    }
    let answered = calls(&a, "friend.send", 1).await;
    let hello = |p: &Value| kind_of(&message_of(p)) == "hello";
    let at = answered.iter().position(hello).unwrap();
    assert_eq!(answered[at]["transportIds"], json!([tid("b")]));
    // Only their answer lets the acceptor send more than its `hello`.
    let inner = b.dev.engine.shared();
    let answer = message_of(&answered[at]);
    let taken = inbound::take(&inner, Peer::default(), Some(tid("a")), &answer).await;
    taken.unwrap();
    for out in b.take().await {
        receive_from(&a, "b", &out.message);
    }

    // The profile follows the hello: it is only kept when its carrier is known as its signer.
    let user = b.user();
    let known = || async {
        let documents = a.engine.friend_documents(user.as_str()).await;
        documents.is_ok_and(|d| d.profile.is_some())
    };
    eventually("the profile of the new friend", known).await;
    let friends = a.engine.friends().await.unwrap();
    assert_eq!(friends[0].user_id, user);
    assert_eq!(friends[0].state, FriendState::Friend);
    a.engine.shutdown().await;
}

#[tokio::test]
async fn a_transport_is_mapped_by_certificate() {
    let rig = rig().await;
    say_ids(&rig, "me").await;
    let other = Other::new();
    other.add_to(&rig.engine, FriendState::Friend, &[("a", &["t1", "t2"])]);
    let inner = rig.engine.shared();

    let of = |id: &str| peer_of(&inner, &tid(id), None).unwrap();

    for transport in ["t1", "t2"] {
        assert_eq!(of(transport).user_id, Some(other.id.clone()));
        assert_eq!(of(transport).device_id.as_deref(), Some("a"));
    }
    assert_eq!(of("nobody"), Default::default());
    assert_eq!(of("me").user_id, Some(own_view(&rig).user_id));
    rig.engine.shutdown().await;
}
