//! A mutual friend hands over what it cached: R knows X and A, A knows X and R. X is a key
//! that signs what X's devices would; R and A are engines on one link.

use std::sync::Arc;

use lapis_domain::{
    KIND_FRIEND_TOKEN, KIND_PRESENCE, KIND_PROFILE, KIND_REVOKED_TOKENS, KIND_STATS, LastSeenHint,
    SignedEnvelope, UserId, encode_last_seen,
};
use serde_json::json;

use super::friend_helpers_tests::{Friend, code, deliver, reader, register};
use super::link_tests::FakeLink;
use super::receive::Received;
use super::relay::{MAX_REQUESTS, build_request};
use super::sink::Audience;
use crate::user_identity::api::require_ready;
use crate::user_identity::test_support::{Dev, TestClock};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

struct Three {
    x: Friend,
    r: Dev,
    a: Dev,
    r_id: UserId,
    a_id: UserId,
    clock: Arc<TestClock>,
    link: Arc<FakeLink>,
}

fn identity(dev: &Dev) -> (UserId, [u8; 32]) {
    let view = require_ready(&dev.engine.shared()).unwrap();
    (view.user_id, view.public_key)
}

async fn three() -> Three {
    let (r, clock) = reader().await;
    let shared = Arc::clone(&clock);
    let a = Dev::with(|config| config.clock = shared).await;
    a.engine.create_identity().await.unwrap();
    let x = Friend::known(&r, &clock);
    register(&a, &x.id, &x.key.public());
    let ((r_id, r_key), (a_id, a_key)) = (identity(&r), identity(&a));
    register(&r, &a_id, &a_key);
    register(&a, &r_id, &r_key);
    let link = FakeLink::new();
    link.attach(&r.engine).await;
    link.attach(&a.engine).await;
    Three {
        x,
        r,
        a,
        r_id,
        a_id,
        clock,
        link,
    }
}

fn profile(x: &Friend, profile_on: bool, stats_on: bool) -> Vec<u8> {
    let relay = json!({"profile": profile_on, "stats": stats_on});
    x.doc(KIND_PROFILE, json!({"displayName": "Xi", "relay": relay}))
}

/// X's documents reach R directly.
async fn publish(t: &Three, profile_on: bool, stats_on: bool) {
    t.clock.advance_ms(61_000);
    let stats = json!({"totalSeconds": 5, "games": [], "recent": []});
    let presence = json!({"state": "online", "lastSeenMs": t.clock.now_ms()});
    for message in [
        profile(&t.x, profile_on, stats_on),
        t.x.doc(KIND_STATS, stats),
        t.x.doc(KIND_PRESENCE, presence),
    ] {
        t.x.send(&t.r, &message).await.unwrap();
    }
}

fn token(x: &Friend, issuer: &UserId, holder: &UserId, age_ms: i64) -> SignedEnvelope {
    let payload = json!({
        "issuer": issuer, "holder": holder, "tokenId": TOKEN,
        "issuedAtMs": x.clock.now_ms() - age_ms,
    });
    x.sign(KIND_FRIEND_TOKEN, &serde_json::to_vec(&payload).unwrap())
}

fn request(t: &Three, about: &UserId, token: SignedEnvelope) -> Vec<u8> {
    t.clock.advance_ms(61_000);
    build_request(&t.a.engine.shared(), about, &t.r_id, token)
        .unwrap()
        .message
}

/// R's answer to a request of A about `about`, as a count of messages.
async fn asked(t: &Three, about: &UserId, token: SignedEnvelope) -> usize {
    let message = request(t, about, token);
    match deliver(&t.r, &t.a_id, &message).await.unwrap() {
        Received::Answered { sent } => sent,
        other => panic!("{other:?}"),
    }
}

async fn good(t: &Three) -> usize {
    asked(t, &t.x.id.clone(), token(&t.x, &t.x.id, &t.a_id, 0)).await
}

#[tokio::test]
async fn a_relay_hands_over_the_originals_and_only_a_last_seen_of_the_presence() {
    let t = three().await;
    publish(&t, true, true).await;
    let ask = token(&t.x, &t.x.id, &t.a_id, 0);
    t.clock.advance_ms(61_000);
    let out = build_request(&t.a.engine.shared(), &t.x.id, &t.r_id, ask).unwrap();
    assert_eq!(out.audience, Audience::User(t.r_id.clone()));
    t.a.engine.shared().documents.send(out);
    while t.link.pump().await {}

    let found = t.a.engine.friend_documents(t.x.id.as_str()).await.unwrap();
    assert!(found.via_relay);
    assert_eq!(found.profile.unwrap().display_name, "Xi");
    assert_eq!(found.stats.unwrap().stats.total_seconds, 5);
    let presence = found.presence.unwrap();
    assert_eq!(presence.state, None);
    let at_r = &t.r.engine.shared().store;
    let at_a = &t.a.engine.shared().store;
    for kind in ["profile", "stats"] {
        let original = at_r.document(&t.x.id, kind).unwrap().unwrap().envelope;
        let relayed = at_a.document(&t.x.id, kind).unwrap().unwrap();
        assert!(relayed.via_relay);
        assert_eq!(relayed.envelope, original);
    }
    let sent = t
        .link
        .sent_count(&Audience::User(t.a_id.clone()), "presence");
    assert_eq!(sent, 0);
}

#[tokio::test]
async fn every_refusal_sends_nothing() {
    let t = three().await;
    let x = t.x.id.clone();
    assert_eq!(good(&t).await, 0, "no cached profile");
    publish(&t, true, true).await;
    assert_eq!(good(&t).await, 3);

    assert_eq!(asked(&t, &x, token(&t.x, &x, &t.r_id, 0)).await, 0);
    assert_eq!(asked(&t, &x, token(&t.x, &t.r_id, &t.a_id, 0)).await, 0);
    let year = 366 * 24 * 60 * 60 * 1000;
    assert_eq!(asked(&t, &x, token(&t.x, &x, &t.a_id, year)).await, 0);
    // Dated ahead (the request is built 61 s later): 10 minutes is taken, a millisecond more
    // is not.
    let ahead = -(10 * 60_000 + 61_000);
    assert_eq!(asked(&t, &x, token(&t.x, &x, &t.a_id, ahead)).await, 3);
    assert_eq!(asked(&t, &x, token(&t.x, &x, &t.a_id, ahead - 1)).await, 0);
    let stranger = Friend::new(&t.clock);
    let theirs = token(&stranger, &stranger.id, &t.a_id, 0);
    assert_eq!(asked(&t, &stranger.id, theirs).await, 0);
    let forged = token(&stranger, &x, &t.a_id, 0);
    assert_eq!(asked(&t, &x, forged).await, 0);

    let message = request(&t, &x, token(&t.x, &x, &t.a_id, 0));
    let other = deliver(&t.r, &x, &message).await.unwrap();
    assert_eq!(other, Received::Dropped, "the peer is not the asker");

    for (ids, sent) in [(vec![TOKEN], 0), (vec![], 3)] {
        t.clock.advance_ms(61_000);
        let revoked = t.x.doc(KIND_REVOKED_TOKENS, json!({"ids": ids}));
        t.x.send(&t.r, &revoked).await.unwrap();
        assert_eq!(good(&t).await, sent);
    }
    publish(&t, false, true).await;
    assert_eq!(good(&t).await, 2, "stats and the last seen");
    publish(&t, true, false).await;
    assert_eq!(good(&t).await, 2, "profile and the last seen");
    assert_eq!(
        t.link
            .sent_count(&Audience::User(t.a_id.clone()), "profile"),
        4
    );
}

#[tokio::test]
async fn a_relayed_copy_must_be_asked_for_and_the_newer_version_wins() {
    let t = three().await;
    let x = t.x.id.clone();
    let hint = encode_last_seen(&LastSeenHint::new(x.clone(), t.clock.now_ms())).unwrap();
    let unasked = deliver(&t.a, &t.r_id, &hint).await.unwrap();
    assert_eq!(unasked, Received::Dropped);
    let older = profile(&t.x, true, true);
    let unasked = deliver(&t.a, &t.r_id, &older).await.unwrap();
    assert_eq!(unasked, Received::Dropped);

    let newer = profile(&t.x, true, true);
    let direct = profile(&t.x, true, true);
    let newest = profile(&t.x, true, true);
    let _ = request(&t, &x, token(&t.x, &x, &t.a_id, 0));
    let stranger = Friend::new(&t.clock);
    let unknown = deliver(&t.a, &stranger.id, &older).await.unwrap();
    assert_eq!(unknown, Received::Dropped);
    deliver(&t.a, &t.r_id, &newer).await.unwrap();
    t.x.send(&t.a, &direct).await.unwrap();
    let lost = code(deliver(&t.a, &t.r_id, &newer).await);
    assert_eq!(lost.0, "document.stale");
    deliver(&t.a, &t.r_id, &newest).await.unwrap();
    let row = t.a.engine.shared().store.document(&x, "profile").unwrap();
    assert!(row.unwrap().via_relay);

    // A hint from the future is capped at now.
    let ahead = LastSeenHint::new(x.clone(), t.clock.now_ms() + 1_000_000);
    let ahead = encode_last_seen(&ahead).unwrap();
    deliver(&t.a, &t.r_id, &ahead).await.unwrap();
    let found = t.a.engine.friend_documents(x.as_str()).await.unwrap();
    assert_eq!(found.presence.unwrap().last_seen_ms, t.clock.now_ms());

    t.clock.advance_ms(600_001);
    let late = deliver(&t.a, &t.r_id, &profile(&t.x, true, true)).await;
    assert_eq!(late.unwrap(), Received::Dropped);
}

#[tokio::test]
async fn the_answer_is_rate_limited_and_the_request_table_is_bounded() {
    let t = three().await;
    publish(&t, true, true).await;
    let message = request(&t, &t.x.id.clone(), token(&t.x, &t.x.id, &t.a_id, 0));
    let mut dropped = 0;
    for _ in 0..31 {
        let result = deliver(&t.r, &t.a_id, &message).await.unwrap();
        dropped += usize::from(result == Received::Dropped);
    }
    assert_eq!(dropped, 1);

    let inner = t.a.engine.shared();
    for _ in 0..MAX_REQUESTS + 3 {
        let about = Friend::new(&t.clock);
        let ask = token(&about, &about.id, &t.a_id, 0);
        build_request(&inner, &about.id, &t.r_id, ask).unwrap();
    }
    assert_eq!(inner.documents.requests().len(), MAX_REQUESTS);
}
