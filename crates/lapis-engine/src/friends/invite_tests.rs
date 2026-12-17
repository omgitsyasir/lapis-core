//! The invite calls: what they refuse, and what an invite that no longer counts gets.

use lapis_domain::{FriendState, InvitePayload};

use super::net_tests::{Side, hand, pump};
use super::support_tests::{code, drain, ready, record};
use crate::user_documents::sink::Audience;
use crate::user_identity::test_support::TestClock;
use crate::{EngineEvent, InviteDto};

async fn users<const N: usize>(names: [&'static str; N]) -> ([Side; N], std::sync::Arc<TestClock>) {
    let clock = TestClock::new();
    let mut sides = Vec::new();
    for name in names {
        sides.push(Side::new(name, &clock).await);
    }
    let sides = sides.try_into().ok().unwrap();
    (sides, clock)
}

async fn made(side: &Side) -> InviteDto {
    side.dev.engine.create_invite(3600).await.unwrap()
}

/// `joiner` accepted an invite of `inviter` that no longer counts: a stranger's request.
async fn only_asks(inviter: &Side, joiner: &Side) {
    let mut events = inviter.dev.engine.subscribe();
    for out in joiner.take().await {
        hand(joiner, inviter, out).await;
    }
    let held = record(&inviter.dev, &joiner.user()).unwrap();
    assert_eq!(held.state, FriendState::Incoming);
    assert!(held.certificate.is_some() && held.token_from_them.is_some());
    // Whatever the publisher says goes to friends, never to them.
    let sent = inviter.take().await;
    assert!(!sent.iter().any(|o| matches!(o.audience, Audience::User(_))));
    let asked = |e: &EngineEvent| matches!(e, EngineEvent::FriendRequestReceived { .. });
    assert!(drain(&mut events).iter().any(asked));
}

#[tokio::test]
async fn a_second_accept_of_an_invite_only_asks_until_it_is_accepted() {
    let ([a, b, c], _clock) = users(["ta", "tb", "tc"]).await;
    let invite = made(&a).await;
    b.dev.engine.accept_invite(&invite.text).await.unwrap();
    pump(&a, &b).await;
    // The raw payload is taken too.
    c.dev.engine.accept_invite(&invite.payload).await.unwrap();
    only_asks(&a, &c).await;

    a.dev.engine.accept_friend(c.user().as_str()).await.unwrap();
    pump(&a, &c).await;
    for (side, other) in [(&a, &c), (&c, &a)] {
        let held = record(&side.dev, &other.user()).unwrap();
        assert_eq!(held.state, FriendState::Friend);
        assert!(held.token_from_them.is_some());
    }
}

#[tokio::test]
async fn a_cancelled_invite_only_asks() {
    let ([a, b], _clock) = users(["ta", "tb"]).await;
    let invite = made(&a).await;
    let open = a.dev.engine.invites().await.unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].invite_id, invite.invite_id);
    assert_eq!(open[0].expires_at_ms, invite.expires_at_ms);
    b.dev.engine.accept_invite(&invite.text).await.unwrap();
    for _ in 0..2 {
        a.dev.engine.cancel_invite(&invite.invite_id).await.unwrap();
    }
    assert!(a.dev.engine.invites().await.unwrap().is_empty());
    only_asks(&a, &b).await;
}

#[tokio::test]
async fn an_invite_that_expired_on_the_way_only_asks() {
    let ([a, b], clock) = users(["ta", "tb"]).await;
    let invite = a.dev.engine.create_invite(60).await.unwrap();
    b.dev.engine.accept_invite(&invite.text).await.unwrap();
    clock.advance_ms(61_000);
    assert!(a.dev.engine.invites().await.unwrap().is_empty());
    let late = b.dev.engine.accept_invite(&invite.text).await.unwrap_err();
    assert_eq!(code(late).0, "invite.expired");
    only_asks(&a, &b).await;
}

#[tokio::test]
async fn the_invite_calls_refuse_what_they_must() {
    let ([a, b], _clock) = users(["ta", "tb"]).await;
    for ttl in [59, 604_801] {
        let (kind, data) = code(a.dev.engine.create_invite(ttl).await.unwrap_err());
        assert_eq!(kind, "invite.invalid");
        assert_eq!(data["paths"], serde_json::json!(["/ttlSeconds"]));
    }
    let invite = made(&a).await;
    let secret = InvitePayload::parse(&invite.text).unwrap().secret;
    let shown = format!("{invite:?}");
    assert!(!shown.contains(&secret) && !shown.contains(&invite.text));

    let accept = async |side: &Side, text: &str| {
        let error = side.dev.engine.accept_invite(text).await.unwrap_err();
        code(error).0
    };
    assert_eq!(accept(&a, &invite.text).await, "invite.invalid");
    assert_eq!(
        accept(&b, "lapis://friend?v=1&i=???").await,
        "invite.invalid"
    );
    b.port
        .rejects
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(accept(&b, &invite.text).await, "invite.invalid");
    assert_eq!(record(&b.dev, &a.user()), None);
    b.port
        .rejects
        .store(false, std::sync::atomic::Ordering::SeqCst);
    b.dev.engine.block(a.user().as_str()).await.unwrap();
    assert_eq!(accept(&b, &invite.text).await, "friends.blocked");
    b.dev.engine.unblock(a.user().as_str()).await.unwrap();

    let unknown = a.dev.engine.cancel_invite("nope").await.unwrap_err();
    assert_eq!(code(unknown).0, "invite.invalid");
    b.dev.engine.accept_invite(&invite.text).await.unwrap();
    pump(&a, &b).await;
    let used = a.dev.engine.cancel_invite(&invite.invite_id).await;
    assert_eq!(code(used.unwrap_err()).0, "invite.used");
}

#[tokio::test]
async fn without_a_transport_there_is_no_invite() {
    let (dev, _clock) = ready().await;
    let error = dev.engine.create_invite(3600).await.unwrap_err();
    assert_eq!(code(error).0, "friends.noTransport");
    let ([a], _clock) = users(["ta"]).await;
    let invite = made(&a).await;
    let error = dev.engine.accept_invite(&invite.text).await.unwrap_err();
    assert_eq!(code(error).0, "friends.noTransport");
}
