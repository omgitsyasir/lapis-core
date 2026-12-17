use lapis_domain::{OpChange, OpKind, UserId, base64url_encode};
use serde_json::json;

use crate::{Store, StoreError};

fn user(n: u8) -> UserId {
    UserId::from_public_key(&[n; 32])
}

fn hash(c: char) -> String {
    c.to_string().repeat(64)
}

/// A `profile` op whose envelope payload names `avatar` (or none).
fn profile_op(store: &Store, entity: &str, avatar: Option<&str>) {
    let mut payload = json!({"displayName": "A"});
    if let Some(avatar) = avatar {
        payload["avatar"] = json!({"hash": avatar, "format": "png", "size": 3});
    }
    let envelope = json!({
        "kind": "profile",
        "userId": entity,
        "payload": base64url_encode(payload.to_string().as_bytes()),
        "sig": "AAAA",
    });
    store
        .write_identity_op(OpKind::Profile, entity, OpChange::Set(envelope))
        .unwrap();
}

#[test]
fn friend_avatar_rows_are_replaced_per_user() {
    let store = Store::open_in_memory().unwrap();
    assert!(store.set_peer_avatar(&user(1), &hash('a'), 1).is_err());
    store.put_peer(&user(1), &[1; 32], 0).unwrap();
    store.set_peer_avatar(&user(1), &hash('a'), 1).unwrap();
    store.set_peer_avatar(&user(1), &hash('b'), 2).unwrap();
    let held = store.peer_avatar(&user(1)).unwrap().unwrap();
    assert_eq!(
        (held.hash.as_str(), held.received_at_ms),
        (hash('b').as_str(), 2)
    );
    assert_eq!(store.friend_avatar_hashes().unwrap().len(), 1);
    let bad = store.set_peer_avatar(&user(1), "ABC", 3).unwrap_err();
    assert!(matches!(bad, StoreError::InvalidBlob(_)));
    assert!(store.clear_peer_avatar(&user(1)).unwrap());
    assert!(!store.clear_peer_avatar(&user(1)).unwrap());
    assert!(store.peer_avatar(&user(1)).unwrap().is_none());
}

#[test]
fn own_avatar_hashes_are_those_of_every_profile_op() {
    let store = Store::open_in_memory().unwrap();
    assert!(store.own_avatar_hashes().unwrap().is_empty());
    profile_op(&store, "me", Some(&hash('a')));
    profile_op(&store, "me", Some(&hash('b')));
    profile_op(&store, "me", None);
    profile_op(&store, "me", Some("not-a-hash"));
    let hashes = store.own_avatar_hashes().unwrap();
    assert_eq!(
        hashes.into_iter().collect::<Vec<_>>(),
        [hash('a'), hash('b')]
    );
}

#[test]
fn only_known_avatars_are_known() {
    let store = Store::open_in_memory().unwrap();
    store.put_peer(&user(1), &[1; 32], 0).unwrap();
    store.set_peer_avatar(&user(1), &hash('c'), 1).unwrap();
    profile_op(&store, "me", Some(&hash('d')));
    assert!(store.avatar_known(&hash('c')).unwrap());
    assert!(store.avatar_known(&hash('d')).unwrap());
    assert!(!store.avatar_known(&hash('e')).unwrap());
    assert!(!store.avatar_known("zz").unwrap());
    assert!(!store.avatar_known("").unwrap());
}

#[test]
fn blob_roots_hold_own_and_friend_avatars_and_wanted_only_the_own() {
    let store = Store::open_in_memory().unwrap();
    store.put_peer(&user(1), &[1; 32], 0).unwrap();
    store.set_peer_avatar(&user(1), &hash('c'), 1).unwrap();
    profile_op(&store, "me", Some(&hash('d')));
    profile_op(&store, "me", Some(&hash('f')));
    let roots = store.blob_roots().unwrap();
    for h in ['c', 'd', 'f'] {
        assert!(roots.blobs.contains(&hash(h)), "{h}");
    }
    assert!(roots.manifests.is_empty());
    let wanted = store.wanted_blobs().unwrap();
    assert!(wanted.blobs.contains(&hash('d')) && wanted.blobs.contains(&hash('f')));
    assert!(!wanted.blobs.contains(&hash('c')));
    assert!(wanted.manifests.is_empty());
    // Removing the friend lets the friend's hash go from the roots.
    store.remove_peer(&user(1)).unwrap();
    assert!(!store.blob_roots().unwrap().blobs.contains(&hash('c')));
}
