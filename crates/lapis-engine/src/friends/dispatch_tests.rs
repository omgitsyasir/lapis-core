//! The outbox over a fake `Service` sidecar.

use lapis_domain::FriendState;
use serde_json::{Value, json};

use super::dispatch::{IN_FLIGHT, QUEUE_CAP};
use super::sidecar_tests::{calls, message_of, rig};
use super::support_tests::{Other, tid};
use crate::test_poll::{eventually, has_code};
use crate::test_remote::settle;
use crate::test_service::{Reply, Rig};
use crate::user_documents::sink::{Audience, Outbound};

pub(super) fn answer(state: &str) -> Reply {
    Reply::Result(json!({ "results": [{ "transport": tid("t1"), "state": state }] }))
}

pub(super) fn send(rig: &Rig, audience: Audience, message: &[u8], ttl: Option<u32>) {
    let out = Outbound::from_wire(audience, message.to_vec(), ttl).unwrap();
    rig.engine.shared().documents.send(out);
}

pub(super) fn friend(rig: &Rig, devices: &[(&str, &[&str])]) -> Other {
    let other = Other::new();
    other.add_to(&rig.engine, FriendState::Friend, devices);
    other
}

/// The `friend.send` calls once nothing more is at work.
async fn all_sends(rig: &Rig, at_least: usize) -> Vec<Value> {
    calls(rig, "friend.send", at_least).await;
    settle().await;
    rig.sidecar.params_of("friend.send")
}

/// The `friend.send` calls that carry one of `messages`, once nothing more is at work. The
/// publisher's own are left out.
pub(super) async fn sends_of(rig: &Rig, messages: &[&[u8]], at_least: usize) -> Vec<Value> {
    let of = || {
        let sent = rig.sidecar.params_of("friend.send").into_iter();
        sent.filter(|p| messages.contains(&message_of(p).as_slice()))
            .collect::<Vec<_>>()
    };
    eventually("the sends", || async { of().len() >= at_least }).await;
    settle().await;
    of()
}

#[tokio::test]
async fn the_queue_keeps_256_in_order_and_says_once_that_it_dropped() {
    let rig = rig().await;
    rig.sidecar.reply("friend.send", answer("delivered"));
    // Nothing of the publisher's may hold a place in the queue.
    settle().await;
    let other = friend(&rig, &[("a", &["t1"])]);

    for n in 0..300 {
        let to = Audience::User(other.id.clone());
        send(&rig, to, format!("m{n}").as_bytes(), None);
    }

    let all: Vec<Vec<u8>> = (0..300).map(|n| format!("m{n}").into_bytes()).collect();
    let all: Vec<&[u8]> = all.iter().map(Vec::as_slice).collect();
    let sent = sends_of(&rig, &all, QUEUE_CAP).await;
    let messages: Vec<Vec<u8>> = sent.iter().map(message_of).collect();
    assert_eq!(messages, all[..QUEUE_CAP]);
    assert!(has_code(&rig.engine, "friends.sendDropped").await);
    let all = rig.engine.diagnostics(Default::default()).await.unwrap();
    let said = all.iter().filter(|d| d.code == "friends.sendDropped");
    assert_eq!(said.count(), 1);
    rig.engine.shutdown().await;
}

#[tokio::test]
async fn one_call_for_each_user_and_at_most_eight_at_once() {
    let rig = rig().await;
    rig.sidecar.reply("friend.send", Reply::Silent);
    let same = friend(&rig, &[("a", &["t1"])]);
    for _ in 0..3 {
        send(&rig, Audience::User(same.id.clone()), b"m", None);
    }
    assert_eq!(all_sends(&rig, 1).await.len(), 1);

    for _ in 0..20 {
        friend(&rig, &[("a", &["t1"])]);
    }
    send(&rig, Audience::Friends, b"all", None);

    let sent = all_sends(&rig, IN_FLIGHT).await;
    assert_eq!(sent.len(), IN_FLIGHT);
    let mut users: Vec<&str> = sent.iter().map(|p| p["userId"].as_str().unwrap()).collect();
    users.sort_unstable();
    users.dedup();
    assert_eq!(users.len(), IN_FLIGHT);
    rig.engine.shutdown().await;
}

#[tokio::test]
async fn a_busy_sidecar_is_asked_once_more_after_a_second() {
    let rig = rig().await;
    rig.sidecar.reply(
        "friend.send",
        Reply::Error {
            code: -32000,
            message: "busy".to_owned(),
            data: Some(json!({ "code": "friends.busy", "retryable": true })),
        },
    );
    let other = friend(&rig, &[("a", &["t1"])]);
    tokio::time::pause();
    let before = tokio::time::Instant::now();

    send(&rig, Audience::User(other.id.clone()), b"m", None);

    sends_of(&rig, &[b"m"], 2).await;
    assert!(before.elapsed() >= std::time::Duration::from_secs(1));
    assert_eq!(sends_of(&rig, &[b"m"], 2).await.len(), 2);
    tokio::time::resume();
    rig.engine.shutdown().await;
}

#[tokio::test]
async fn the_ttl_follows_the_message_and_the_scope_is_always_friend() {
    let rig = rig().await;
    rig.sidecar.reply("friend.send", answer("unreachable"));
    let other = friend(&rig, &[("a", &["t1"])]);
    let nowhere = friend(&rig, &[]);

    send(&rig, Audience::Friends, b"presence", None);
    let to = Audience::User(other.id.clone());
    send(&rig, to, b"held", Some(604_800));
    send(&rig, Audience::User(nowhere.id.clone()), b"lost", None);

    let messages: [&[u8]; 3] = [b"presence", b"held", b"lost"];
    let sent = sends_of(&rig, &messages, 2).await;
    // What reaches nobody is not sent another way, and nobody to write to means no call.
    assert_eq!(sent.len(), 2);
    let of = |message: &[u8]| {
        let found = sent.iter().find(|p| message_of(p) == message);
        found.unwrap().clone()
    };
    let (presence, held) = (of(b"presence"), of(b"held"));
    assert!(presence.get("ttlSeconds").is_none());
    assert_eq!(held["ttlSeconds"], 604_800);
    assert_eq!(presence["scope"], "friend");
    assert_eq!(held["scope"], "friend");
    rig.engine.shutdown().await;
}
