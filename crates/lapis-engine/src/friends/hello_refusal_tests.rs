//! What a `hello` must prove, message by message.

use lapis_domain::{
    FriendField, FriendState, FriendTokenPayload, HelloPayload, KIND_FRIEND_TOKEN, KIND_HELLO,
    SignedEnvelope, TransportId, UserId, base64url_encode, encode_envelope,
};
use serde_json::json;

use super::inbound;
use super::support_tests::{Other, ready, record, tid, view};
use crate::DiagnosticFilter;
use crate::user_documents::peers::Peer;
use crate::user_documents::receive::Received;
use crate::user_identity::test_support::{Dev, TestClock};

/// A good `hello` of `other` to the user of `dev`, over the transport `t1`.
pub(super) fn hello(dev: &Dev, clock: &TestClock, other: &Other) -> HelloPayload {
    let token = FriendTokenPayload {
        issuer: other.id.clone(),
        holder: view(dev).user_id,
        token_id: "0".repeat(32),
        issued_at_ms: clock.now_ms(),
    };
    HelloPayload {
        issued_at_ms: clock.now_ms(),
        to: view(dev).user_id,
        public_key: base64url_encode(&other.key.public()),
        certificate: other.certificate("d1", &["t1"], 1),
        token: signed_token(other, &token),
        invite_secret: None,
        wants_reply: true,
    }
}

fn signed_token(by: &Other, token: &FriendTokenPayload) -> SignedEnvelope {
    let bytes = serde_json::to_vec(token).unwrap();
    by.key.sign_envelope(KIND_FRIEND_TOKEN, &bytes).unwrap()
}

pub(super) fn sign(other: &Other, hello: &HelloPayload) -> SignedEnvelope {
    let bytes = serde_json::to_vec(hello).unwrap();
    other.key.sign_envelope(KIND_HELLO, &bytes).unwrap()
}

pub(super) async fn arrive(dev: &Dev, envelope: &SignedEnvelope, over: &str) -> Received {
    let bytes = encode_envelope(envelope).unwrap();
    let inner = dev.engine.shared();
    let via: Option<TransportId> = Some(tid(over));
    inbound::take(&inner, Peer::default(), via, &bytes)
        .await
        .unwrap()
}

/// A `hello` in the name of `named` in which everything is signed by the key it carries, that
/// of `signer`: only that the key does not hash to the name tells it apart.
fn named_for_another(good: &HelloPayload, named: &Other, signer: &Other) -> SignedEnvelope {
    let renamed = |from: &SignedEnvelope| {
        let bytes = from.payload_bytes().unwrap();
        let mut envelope = signer.key.sign_envelope(&from.kind, &bytes).unwrap();
        envelope.user_id = named.id.clone();
        envelope
    };
    let mut hello = good.clone();
    hello.public_key = base64url_encode(&signer.key.public());
    hello.certificate = renamed(&good.certificate);
    hello.token = renamed(&good.token);
    let mut envelope = sign(signer, &hello);
    envelope.user_id = named.id.clone();
    envelope
}

#[tokio::test]
async fn a_hello_that_proves_less_than_it_must_is_dropped() {
    let (dev, clock) = ready().await;
    let (other, third) = (Other::new(), Other::new());
    let good = hello(&dev, &clock, &other);
    let mut bad: Vec<(&str, SignedEnvelope, &str)> = Vec::new();
    let mut edit = |name, change: &dyn Fn(&mut HelloPayload)| {
        let mut hello = good.clone();
        change(&mut hello);
        bad.push((name, sign(&other, &hello), "t1"));
    };
    edit("to", &|h| h.to = third.id.clone());
    edit("holder", &|h| h.token = hello(&dev, &clock, &third).token);
    edit("token to another", &|h| {
        let token = FriendTokenPayload {
            issuer: other.id.clone(),
            holder: third.id.clone(),
            token_id: "0".repeat(32),
            issued_at_ms: 1,
        };
        h.token = signed_token(&other, &token);
    });
    edit("certificate of another", &|h| {
        h.certificate = third.certificate("d1", &["t1"], 1);
    });
    edit("certificate signed by another", &|h| {
        h.certificate.sig = third.certificate("d1", &["t1"], 1).sig;
    });
    edit("token signed by another", &|h| {
        h.token.sig = sign(&third, &good).sig;
    });
    edit("old", &|h| h.issued_at_ms -= 9 * 24 * 60 * 60 * 1000);
    bad.push(("transport", sign(&other, &good), "t2"));
    let mut forged = sign(&other, &good);
    forged.sig = sign(&third, &good).sig;
    bad.push(("signature", forged, "t1"));
    bad.push(("key", named_for_another(&good, &other, &third), "t1"));

    for (name, envelope, over) in bad {
        let got = arrive(&dev, &envelope, over).await;
        assert_eq!(got, Received::Dropped, "{name}");
        assert_eq!(record(&dev, &other.id), None, "{name}");
    }
    let got = arrive(&dev, &sign(&other, &good), "t1").await;
    assert_eq!(got, Received::stored(KIND_HELLO));
    let held = record(&dev, &other.id).unwrap();
    assert_eq!(held.state, FriendState::Incoming);
}

#[tokio::test]
async fn the_51st_request_is_dropped_with_a_diagnostic() {
    let (dev, clock) = ready().await;
    let store = &dev.engine.shared().store;
    for n in 0..50u8 {
        let user = UserId::from_public_key(&[n; 32]);
        let change = [(FriendField::State, Some(json!(FriendState::Incoming)))];
        store.write_friend_fields(&user, &change).unwrap();
    }
    let other = Other::new();

    let got = arrive(&dev, &sign(&other, &hello(&dev, &clock, &other)), "t1").await;

    assert_eq!(got, Received::Dropped);
    assert_eq!(record(&dev, &other.id), None);
    assert_eq!(store.peer_key(&other.id).unwrap(), None);
    let logged = dev.engine.diagnostics(DiagnosticFilter::default()).await;
    let logged = logged.unwrap();
    assert!(logged.iter().any(|d| d.code == "friends.tooManyRequests"));
}
