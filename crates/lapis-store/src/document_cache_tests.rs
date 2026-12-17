use lapis_domain::UserId;
use serde_json::{Value, json};

use crate::{DocRow, PendingRotation, PutOutcome, Store, StoreError};

fn user(n: u8) -> UserId {
    UserId::from_public_key(&[n; 32])
}

fn doc(kind: &str, version: &str, body: Value) -> DocRow {
    DocRow {
        kind: kind.into(),
        version: version.into(),
        issued_at_ms: 10,
        received_at_ms: 20,
        via_relay: false,
        doc: body,
        envelope: Some(format!("{{\"kind\":\"{kind}\"}}")),
    }
}

fn presence(version: &str, last_seen: i64, hint: bool) -> DocRow {
    let body = if hint {
        json!({"lastSeenMs": last_seen, "hint": true})
    } else {
        json!({"state": "online", "lastSeenMs": last_seen})
    };
    let mut row = doc("presence", version, body);
    if hint {
        row.envelope = None;
        row.via_relay = true;
    }
    row
}

fn store_with_peer() -> Store {
    let store = Store::open_in_memory().unwrap();
    store.put_peer(&user(1), &[1; 32], 5).unwrap();
    store
}

const V1: &str = "0000000000000001-000000";
const V2: &str = "0000000000000002-000000";
const V3: &str = "0000000000000003-000000";

#[test]
fn peers_are_idempotent_and_keep_their_key() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(store.peer_key(&user(1)).unwrap(), None);
    store.put_peer(&user(1), &[1; 32], 5).unwrap();
    store.put_peer(&user(1), &[1; 32], 99).unwrap();
    store.put_peer(&user(2), &[2; 32], 6).unwrap();
    assert_eq!(store.peer_key(&user(1)).unwrap(), Some([1; 32]));
    let peers = store.peers().unwrap();
    assert_eq!(peers.len(), 2);
    let first = peers.iter().find(|p| p.user_id == user(1)).unwrap();
    assert_eq!((first.public_key, first.added_at_ms), ([1; 32], 5));
    // Another key for a known user is refused and changes nothing.
    assert!(store.put_peer(&user(1), &[9; 32], 7).is_err());
    assert_eq!(store.peer_key(&user(1)).unwrap(), Some([1; 32]));
}

#[test]
fn put_document_keeps_the_newest_version() {
    let store = store_with_peer();
    let id = user(1);
    let first = doc("profile", V2, json!({"displayName": "Two"}));
    assert_eq!(store.put_document(&id, &first).unwrap(), PutOutcome::Stored);
    // An equal and an older version are stale and leave the row untouched.
    let mut equal = doc("profile", V2, json!({"displayName": "Equal"}));
    equal.received_at_ms = 999;
    assert_eq!(store.put_document(&id, &equal).unwrap(), PutOutcome::Stale);
    let older = doc("profile", V1, json!({"displayName": "One"}));
    assert_eq!(store.put_document(&id, &older).unwrap(), PutOutcome::Stale);
    assert_eq!(store.document(&id, "profile").unwrap(), Some(first));
    let newer = doc("profile", V3, json!({"displayName": "Three"}));
    assert_eq!(store.put_document(&id, &newer).unwrap(), PutOutcome::Stored);
    assert_eq!(store.document(&id, "profile").unwrap(), Some(newer));
    // Kinds are independent; the list is by kind.
    let stats = doc("stats", V1, json!({"totalSeconds": 1}));
    store.put_document(&id, &stats).unwrap();
    let kinds: Vec<String> = store
        .documents_of(&id)
        .unwrap()
        .into_iter()
        .map(|d| d.kind)
        .collect();
    assert_eq!(kinds, ["profile", "stats"]);
    assert!(store.document(&id, "presence").unwrap().is_none());
}

#[test]
fn only_the_cached_kinds_for_known_peers_are_stored() {
    let store = store_with_peer();
    for kind in ["keyRotation", "avatarChunk", "ownPresence", ""] {
        let row = doc(kind, V1, json!({}));
        assert!(store.put_document(&user(1), &row).is_err(), "{kind}");
    }
    let row = doc("profile", V1, json!({}));
    let error = store.put_document(&user(2), &row).unwrap_err();
    assert!(matches!(error, StoreError::NotFound { .. }));
    assert!(store.documents_of(&user(2)).unwrap().is_empty());
    // A hint is only ever a presence.
    let mut hint = doc("profile", V1, json!({"hint": true, "lastSeenMs": 1}));
    hint.envelope = None;
    assert!(store.put_document(&user(1), &hint).is_err());
}

#[test]
fn a_last_seen_hint_only_raises_and_never_stands_in_the_way_of_a_direct_presence() {
    let store = store_with_peer();
    let id = user(1);
    let held = || store.document(&id, "presence").unwrap().unwrap();
    let put = |row: &DocRow| store.put_document(&id, row).unwrap();
    // Alone, a hint is stored; one that does not raise lastSeenMs is stale.
    assert_eq!(put(&presence(V3, 100, true)), PutOutcome::Stored);
    assert_eq!(put(&presence(V3, 100, true)), PutOutcome::Stale);
    assert_eq!(put(&presence(V3, 300, true)), PutOutcome::Stored);
    // A direct presence replaces the hint even with an older version, keeping the later time.
    let direct = presence(V1, 250, false);
    assert_eq!(put(&direct), PutOutcome::Stored);
    assert_eq!(held().version, V1);
    assert_eq!(held().doc["lastSeenMs"], 300);
    assert_eq!(held().envelope, direct.envelope);
    // On a direct presence a hint raises the time and changes nothing else.
    let before = held();
    let mut loud = presence(V3, 9_000, true);
    loud.received_at_ms = 999;
    assert_eq!(put(&loud), PutOutcome::Stored);
    let mut raised = before;
    raised.doc["lastSeenMs"] = 9_000.into();
    assert_eq!(held(), raised);
    assert_eq!(put(&presence(V3, 9_000, true)), PutOutcome::Stale);
    // A direct presence sent before the hint and delivered after it is not stale.
    assert_eq!(put(&presence(V2, 400, false)), PutOutcome::Stored);
    assert_eq!(held().doc["lastSeenMs"], 400);
    assert_eq!(put(&presence(V2, 400, false)), PutOutcome::Stale);
}

fn rotation(old: u8, new: u8, version: &str) -> PendingRotation {
    PendingRotation {
        old_user_id: user(old),
        new_user_id: user(new),
        new_public_key: [new; 32],
        at_ms: 5,
        version: version.into(),
        seen_at_ms: 6,
        envelope: "{}".into(),
    }
}

#[test]
fn remove_peer_deletes_documents_avatar_and_rotation_together() {
    let store = store_with_peer();
    store.put_peer(&user(2), &[2; 32], 5).unwrap();
    for u in [user(1), user(2)] {
        store
            .put_document(&u, &doc("profile", V1, json!({})))
            .unwrap();
        store.set_peer_avatar(&u, &"ab".repeat(32), 1).unwrap();
    }
    store.put_pending_rotation(&rotation(1, 7, V1)).unwrap();
    store.put_pending_rotation(&rotation(2, 8, V1)).unwrap();

    assert!(store.remove_peer(&user(1)).unwrap());
    assert!(!store.remove_peer(&user(1)).unwrap());
    assert!(store.peer_key(&user(1)).unwrap().is_none());
    assert!(store.documents_of(&user(1)).unwrap().is_empty());
    assert!(store.peer_avatar(&user(1)).unwrap().is_none());
    assert!(store.pending_rotation(&user(1)).unwrap().is_none());
    // Another user is untouched.
    assert_eq!(store.documents_of(&user(2)).unwrap().len(), 1);
    assert!(store.peer_avatar(&user(2)).unwrap().is_some());
    assert!(store.pending_rotation(&user(2)).unwrap().is_some());
}

#[test]
fn rekey_peer_moves_documents_without_their_envelope_and_the_avatar() {
    let store = store_with_peer();
    store
        .put_document(&user(1), &doc("profile", V2, json!({"displayName": "A"})))
        .unwrap();
    store
        .put_document(&user(1), &doc("stats", V1, json!({})))
        .unwrap();
    store
        .set_peer_avatar(&user(1), &"cd".repeat(32), 3)
        .unwrap();
    store.put_pending_rotation(&rotation(1, 5, V1)).unwrap();

    store.rekey_peer(&user(1), &user(5), &[5; 32]).unwrap();

    assert!(store.peer_key(&user(1)).unwrap().is_none());
    assert_eq!(store.peer_key(&user(5)).unwrap(), Some([5; 32]));
    assert!(store.documents_of(&user(1)).unwrap().is_empty());
    let moved = store.documents_of(&user(5)).unwrap();
    assert_eq!(moved.len(), 2);
    assert!(moved.iter().all(|d| d.envelope.is_none()));
    assert_eq!(moved[0].doc["displayName"], "A");
    assert!(store.peer_avatar(&user(1)).unwrap().is_none());
    assert_eq!(
        store.peer_avatar(&user(5)).unwrap().unwrap().hash,
        "cd".repeat(32)
    );
    assert!(store.pending_rotations().unwrap().is_empty());
    // The first document of the new key replaces the moved one when it is newer.
    let fresh = doc("profile", V3, json!({"displayName": "B"}));
    assert_eq!(
        store.put_document(&user(5), &fresh).unwrap(),
        PutOutcome::Stored
    );
    assert!(
        store
            .document(&user(5), "profile")
            .unwrap()
            .unwrap()
            .envelope
            .is_some()
    );
}

#[test]
fn rekey_peer_refuses_unknown_and_known_ids() {
    let store = store_with_peer();
    store.put_peer(&user(2), &[2; 32], 5).unwrap();
    let unknown = store.rekey_peer(&user(9), &user(5), &[5; 32]).unwrap_err();
    assert!(matches!(unknown, StoreError::NotFound { .. }));
    assert!(store.rekey_peer(&user(1), &user(2), &[2; 32]).is_err());
    assert!(store.rekey_peer(&user(1), &user(1), &[1; 32]).is_err());
    assert_eq!(store.peers().unwrap().len(), 2);
}
