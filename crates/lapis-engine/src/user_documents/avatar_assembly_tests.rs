//! A friend's avatar arriving in chunks.

use super::friend_helpers_tests::{Friend, code, hash_of, png, reader};
use super::receive::Received;
use crate::user_identity::test_support::Dev;

/// 11 chunks.
const BIG: usize = 10 * 24_576 + 100;

fn held(dev: &Dev, friend: &Friend) -> Option<String> {
    let store = &dev.engine.shared().store;
    store.peer_avatar(&friend.id).unwrap().map(|row| row.hash)
}

fn open(dev: &Dev) -> usize {
    dev.engine.shared().documents.assembly().len()
}

async fn send_all(dev: &Dev, friend: &Friend, messages: &[Vec<u8>]) {
    for message in messages {
        friend.send(dev, message).await.unwrap();
    }
}

#[tokio::test]
async fn eleven_chunks_assemble_in_any_order_and_a_repeat_changes_nothing() {
    let (dev, clock) = reader().await;
    for shuffled in [false, true] {
        let friend = Friend::known(&dev, &clock);
        let avatar = png(BIG);
        let hash = hash_of(&avatar);
        let mut chunks = friend.chunks(&avatar, &hash);
        assert_eq!(chunks.len(), 11);
        if shuffled {
            chunks.reverse();
            chunks.swap(2, 7);
        }
        friend
            .send(&dev, &friend.profile_with_avatar(&avatar))
            .await
            .unwrap();
        send_all(&dev, &friend, &chunks[..10]).await;
        send_all(&dev, &friend, &chunks[..1]).await;
        assert_eq!(held(&dev, &friend), None);
        let last = friend.send(&dev, &chunks[10]).await.unwrap();
        assert_eq!(last, Received::stored("avatar"));
        assert_eq!(held(&dev, &friend), Some(hash.clone()));
        assert_eq!(dev.engine.avatar(&hash).await.unwrap(), avatar);
        // A hello sends it again: nothing is buffered or changed.
        let again = friend.send(&dev, &chunks[0]).await.unwrap();
        assert_eq!(again, Received::Stored { kinds: Vec::new() });
        assert_eq!(open(&dev), 0);
    }
}

#[tokio::test]
async fn chunks_before_their_profile_wait_and_an_unnamed_hash_is_never_stored() {
    let (dev, clock) = reader().await;
    let friend = Friend::known(&dev, &clock);
    let (avatar, other) = (png(30_000), png(30_001));
    friend
        .send(&dev, &friend.profile_with_avatar(&other))
        .await
        .unwrap();
    send_all(&dev, &friend, &friend.chunks(&avatar, &hash_of(&avatar))).await;
    assert_eq!(held(&dev, &friend), None);
    friend
        .send(&dev, &friend.profile_with_avatar(&avatar))
        .await
        .unwrap();
    assert_eq!(held(&dev, &friend), Some(hash_of(&avatar)));

    // A new avatar replaces the old row, and a profile without one drops it.
    clock.advance_ms(61_000);
    friend
        .send(&dev, &friend.profile_with_avatar(&other))
        .await
        .unwrap();
    send_all(&dev, &friend, &friend.chunks(&other, &hash_of(&other))).await;
    assert_eq!(held(&dev, &friend), Some(hash_of(&other)));
    clock.advance_ms(61_000);
    friend.send(&dev, &friend.profile("Ada")).await.unwrap();
    assert_eq!(held(&dev, &friend), None);
}

#[tokio::test]
async fn an_unfinished_avatar_is_thrown_away_after_ten_minutes() {
    let (dev, clock) = reader().await;
    let friend = Friend::known(&dev, &clock);
    let avatar = png(30_000);
    let hash = hash_of(&avatar);
    let chunks = friend.chunks(&avatar, &hash);
    friend
        .send(&dev, &friend.profile_with_avatar(&avatar))
        .await
        .unwrap();
    send_all(&dev, &friend, &chunks[..1]).await;
    clock.advance_ms(600_001);
    assert_eq!(
        dev.engine.avatar(&hash).await.unwrap_err().code,
        "avatar.unknown"
    );
    assert_eq!(open(&dev), 0);
    let late = friend.chunks(&avatar, &hash);
    send_all(&dev, &friend, &late[1..]).await;
    assert_eq!(held(&dev, &friend), None);
    assert_eq!(open(&dev), 1);
    send_all(&dev, &friend, &late[..1]).await;
    assert_eq!(held(&dev, &friend), Some(hash));
}

#[tokio::test]
async fn disagreeing_wrong_and_oversized_chunks_are_refused() {
    let (dev, clock) = reader().await;
    let friend = Friend::known(&dev, &clock);
    let avatar = png(30_000);
    let hash = hash_of(&avatar);
    let chunks = friend.chunks(&avatar, &hash);
    send_all(&dev, &friend, &chunks[..1]).await;
    let other_count = friend.chunk(&hash, 1, 3, &avatar[..10]);
    friend.send(&dev, &other_count).await.unwrap();
    assert_eq!(open(&dev), 0);

    let wrong = "0".repeat(64);
    let wrong = friend.chunks(&avatar, &wrong);
    send_all(&dev, &friend, &wrong[..1]).await;
    let refused = code(friend.send(&dev, &wrong[1]).await);
    assert_eq!(refused.0, "avatar.invalid");
    assert_eq!(refused.1["reason"], "hashMismatch");
    assert_eq!(open(&dev), 0);
    assert_eq!(held(&dev, &friend), None);

    let raw_frame = |index: u32, count: u32, len: usize| {
        let header = serde_json::json!({
            "version": friend.version(), "issuedAtMs": clock.now_ms(),
            "hash": hash, "index": index, "count": count,
        });
        let mut payload = serde_json::to_vec(&header).unwrap();
        payload.push(b'\n');
        payload.resize(payload.len() + len, 7);
        friend.wire(lapis_domain::KIND_AVATAR_CHUNK, &payload)
    };
    for bad in [
        raw_frame(0, 13, 10),
        raw_frame(0, 2, 24_577),
        raw_frame(2, 2, 1),
    ] {
        assert_eq!(code(friend.send(&dev, &bad).await).0, "document.invalid");
    }
    assert_eq!(open(&dev), 0);
}

#[tokio::test]
async fn the_buffers_of_many_senders_are_bounded() {
    let (dev, clock) = reader().await;
    let most = super::avatar_assembly::MAX_OPEN;
    let avatar = png(30_000);
    for _ in 0..most + 5 {
        let friend = Friend::known(&dev, &clock);
        send_all(
            &dev,
            &friend,
            &friend.chunks(&avatar, &hash_of(&avatar))[..1],
        )
        .await;
    }
    assert_eq!(open(&dev), most);
}
