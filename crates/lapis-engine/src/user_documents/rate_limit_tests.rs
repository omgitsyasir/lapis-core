//! Ten documents and thirty messages a minute for each sender.

use super::friend_helpers_tests::{Friend, deliver, hash_of, png, reader};
use super::peers::{Peer, register_peer};
use super::receive::{Received, receive};
use crate::DiagnosticFilter;
use crate::user_identity::test_support::Dev;

async fn accepted(dev: &Dev, friend: &Friend, bytes: Vec<u8>) -> bool {
    friend.send(dev, &bytes).await.unwrap() != Received::Dropped
}

async fn notes(dev: &Dev) -> usize {
    let found = dev
        .engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    found
        .iter()
        .filter(|d| d.code == "friends.rateLimited")
        .count()
}

#[tokio::test]
async fn the_limits_hold_per_sender_in_a_sliding_window() {
    let (dev, clock) = reader().await;
    let noisy = Friend::known(&dev, &clock);
    let quiet = Friend::known(&dev, &clock);
    for _ in 0..10 {
        assert!(accepted(&dev, &noisy, noisy.profile("Ada")).await);
    }
    assert!(!accepted(&dev, &noisy, noisy.profile("Ada")).await);
    for _ in 0..19 {
        assert!(accepted(&dev, &noisy, noisy.wire("hello", b"{}")).await);
    }
    assert!(!accepted(&dev, &noisy, noisy.wire("hello", b"{}")).await);
    assert!(accepted(&dev, &quiet, quiet.profile("Bo")).await);
    assert_eq!(notes(&dev).await, 1);

    clock.advance_ms(59_999);
    assert!(!accepted(&dev, &noisy, noisy.wire("hello", b"{}")).await);
    clock.advance_ms(1);
    assert!(accepted(&dev, &noisy, noisy.profile("Ada")).await);
}

#[tokio::test]
async fn an_avatar_and_ten_documents_fit_in_a_minute() {
    let (dev, clock) = reader().await;
    let friend = Friend::known(&dev, &clock);
    let avatar = png(12 * 100);
    let hash = hash_of(&avatar);
    for index in 0..12 {
        let chunk = friend.chunk(&hash, index, 12, &avatar[index as usize * 100..][..100]);
        assert!(accepted(&dev, &friend, chunk).await);
    }
    for _ in 0..10 {
        assert!(accepted(&dev, &friend, friend.profile("Ada")).await);
    }
}

#[tokio::test]
async fn senders_nobody_knows_share_one_bucket_and_the_table_stays_small() {
    let (dev, clock) = reader().await;
    let inner = dev.engine.shared();
    let mut dropped = 0;
    for _ in 0..40 {
        let stranger = Friend::new(&clock);
        let result = deliver(&dev, &stranger.id, &stranger.profile("Eve")).await;
        dropped += usize::from(result.unwrap() == Received::Dropped);
    }
    // Ten documents of the shared bucket; the rest is over one limit or the other.
    assert_eq!(dropped, 30);
    let nameless = receive(&inner, Peer::default(), b"{}").await.unwrap();
    assert_eq!(nameless, Received::Dropped);
    assert_eq!(inner.documents.limits().len(), 1);

    let friend = Friend::new(&clock);
    register_peer(&inner, &friend.id, &friend.key.public()).unwrap();
    clock.advance_ms(60_001);
    assert!(accepted(&dev, &friend, friend.profile("Ada")).await);
    assert_eq!(inner.documents.limits().len(), 1);
}
