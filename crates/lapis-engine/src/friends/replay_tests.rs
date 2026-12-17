//! What a `hello` may no longer do: replays, repeats, old keys, and claims on the transports of
//! others.

use lapis_domain::{
    DeviceCertificate, FriendField, FriendState, KIND_DEVICE_CERTIFICATE, KIND_HELLO,
    MAX_CERTIFICATE_PAYLOAD_BYTES, SignedEnvelope, UserId,
};
use serde_json::json;

use super::hello_refusal_tests::{arrive, hello, sign};
use super::removal;
use super::support_tests::{Kept, Other, ready, record, tid};
use crate::test_remote::settle;
use crate::user_documents::receive::Received;
use crate::user_identity::test_support::{Dev, TestClock};

/// A `hello` of `other` from the device `device`, issued now.
pub(super) fn from_device(
    dev: &Dev,
    clock: &TestClock,
    other: &Other,
    device: &str,
) -> SignedEnvelope {
    let mut hello = hello(dev, clock, other);
    hello.certificate = other.certificate(device, &["t1"], 1);
    sign(other, &hello)
}

fn device_of(dev: &Dev, user: &UserId) -> Option<String> {
    let certificate = record(dev, user)?.certificate?;
    let bytes = certificate.payload_bytes().ok()?;
    let certificate = DeviceCertificate::from_payload(&bytes).ok()?;
    Some(certificate.device_id)
}

fn added_at(dev: &Dev, user: &UserId) -> i64 {
    record(dev, user).unwrap().added_at_ms
}

#[tokio::test]
async fn f2_2_a_removal_never_forgets_a_transport_that_another_record_names() {
    let (dev, _clock) = ready().await;
    let inner = dev.engine.shared();
    let (friend, claimer, paired) = (Other::new(), Other::new(), Other::new());
    friend.add(&dev, FriendState::Friend, &[("a", &["t-f"])]);
    claimer.add(&dev, FriendState::Friend, &[("a", &["t-c", "t-f", "t-p"])]);
    paired.add(&dev, FriendState::Outgoing, &[]);
    let change = [(FriendField::PairTransport, Some(json!(tid("t-p"))))];
    inner
        .store
        .write_friend_fields(&paired.id, &change)
        .unwrap();

    let gone = removal::remove(&inner, claimer.id.as_str()).unwrap();
    assert_eq!(gone, [tid("t-c")], "t-f and t-p are of others");

    let asker = Other::new();
    asker.add(&dev, FriendState::Incoming, &[]);
    asker.hold_certificate(&dev, "t-a");
    let declined = removal::remove(&inner, asker.id.as_str()).unwrap();
    assert!(declined.is_empty(), "a request's claim");
    let asker = Other::new();
    asker.add(&dev, FriendState::Incoming, &[]);
    asker.hold_certificate(&dev, "t-b");
    let blocked = removal::block(&inner, asker.id.as_str()).unwrap();
    assert!(blocked.is_empty());

    let gone = removal::remove(&inner, friend.id.as_str()).unwrap();
    assert_eq!(gone, [tid("t-f")], "nobody else names it now");
}

#[tokio::test]
async fn f2_3_accepting_a_request_dates_the_record_anew() {
    let (dev, clock) = ready().await;
    let asker = Other::new();
    asker.add(&dev, FriendState::Incoming, &[]);
    assert_eq!(added_at(&dev, &asker.id), 1000);

    dev.engine.accept_friend(asker.id.as_str()).await.unwrap();

    assert_eq!(added_at(&dev, &asker.id), clock.now_ms());
}

#[tokio::test]
async fn f2_4_a_request_keeps_its_first_certificate_and_a_friend_is_refreshed_rarely() {
    let (dev, clock) = ready().await;
    let asker = Other::new();
    let first = from_device(&dev, &clock, &asker, "d1");
    assert_eq!(
        arrive(&dev, &first, "t1").await,
        Received::stored(KIND_HELLO)
    );
    let held = record(&dev, &asker.id);
    clock.advance_ms(60 * 60 * 1000);
    let again = from_device(&dev, &clock, &asker, "d2");
    assert_eq!(arrive(&dev, &again, "t1").await, Received::Dropped);
    assert_eq!(record(&dev, &asker.id), held);

    let friend = Other::new();
    friend.add(&dev, FriendState::Friend, &[]);
    for (wait, device, kept) in [(0, "d1", "d1"), (1000, "d2", "d1"), (600_000, "d3", "d3")] {
        clock.advance_ms(wait);
        let sent = from_device(&dev, &clock, &friend, device);
        assert_eq!(
            arrive(&dev, &sent, "t1").await,
            Received::stored(KIND_HELLO)
        );
        assert_eq!(device_of(&dev, &friend.id).as_deref(), Some(kept));
    }
}

#[tokio::test]
async fn f2_4_a_certificate_over_the_cap_drops_the_hello() {
    let (dev, clock) = ready().await;
    let other = Other::new();
    let certificate = DeviceCertificate {
        user_id: other.id.clone(),
        device_id: "d1".to_owned(),
        transport_ids: [
            "t1".to_owned(),
            "y".repeat(128),
            "z".repeat(128),
            "w".repeat(128),
        ]
        .iter()
        .map(|id| tid(id))
        .collect(),
        issued_at_ms: 1,
        serial: "0".repeat(16),
    };
    let bytes = serde_json::to_vec(&certificate).unwrap();
    assert!(bytes.len() > MAX_CERTIFICATE_PAYLOAD_BYTES);
    let mut sent = hello(&dev, &clock, &other);
    sent.certificate = other
        .key
        .sign_envelope(KIND_DEVICE_CERTIFICATE, &bytes)
        .unwrap();

    let got = arrive(&dev, &sign(&other, &sent), "t1").await;

    assert_eq!(got, Received::Dropped);
    assert_eq!(record(&dev, &other.id), None);
}

#[tokio::test]
async fn f2_5_a_replayed_hello_changes_nothing_and_is_not_answered() {
    let (dev, clock) = ready().await;
    let kept = Kept::attach(&dev);
    let friend = Other::new();
    friend.add(&dev, FriendState::Friend, &[]);
    let first = from_device(&dev, &clock, &friend, "d1");
    clock.advance_ms(600_000);
    let second = from_device(&dev, &clock, &friend, "d2");
    for sent in [&first, &second] {
        assert_eq!(arrive(&dev, sent, "t1").await, Received::stored(KIND_HELLO));
        clock.advance_ms(600_000);
    }
    let held = record(&dev, &friend.id);
    settle().await;
    assert_eq!(kept.of(KIND_HELLO).len(), 2);

    for replay in [&first, &second, &first] {
        assert_eq!(arrive(&dev, replay, "t1").await, Received::Dropped);
    }
    settle().await;
    assert_eq!(record(&dev, &friend.id), held);
    assert_eq!(kept.of(KIND_HELLO).len(), 2, "each is answered once");
}

#[tokio::test]
async fn f2_5_a_hello_from_before_a_removal_makes_no_request() {
    let (dev, clock) = ready().await;
    let friend = Other::new();
    friend.add(&dev, FriendState::Friend, &[]);
    let taken = from_device(&dev, &clock, &friend, "d1");
    arrive(&dev, &taken, "t1").await;
    clock.advance_ms(1000);
    let queued = from_device(&dev, &clock, &friend, "d1");
    clock.advance_ms(1000);
    dev.engine.remove_friend(friend.id.as_str()).await.unwrap();
    settle().await;

    for old in [&taken, &queued] {
        assert_eq!(arrive(&dev, old, "t1").await, Received::Dropped);
    }
    assert_eq!(record(&dev, &friend.id), None);

    clock.advance_ms(1000);
    let new = from_device(&dev, &clock, &friend, "d1");
    assert_eq!(arrive(&dev, &new, "t1").await, Received::stored(KIND_HELLO));
}
