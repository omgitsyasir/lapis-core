use lapis_domain::UserId;

use crate::{PendingRotation, PutOutcome, Store, StoreError};

fn user(n: u8) -> UserId {
    UserId::from_public_key(&[n; 32])
}

fn rotation(new: u8, version: &str) -> PendingRotation {
    PendingRotation {
        old_user_id: user(1),
        new_user_id: user(new),
        new_public_key: [new; 32],
        at_ms: 5,
        version: version.into(),
        seen_at_ms: 6,
        envelope: format!("{{\"to\":{new}}}"),
    }
}

#[test]
fn the_newest_version_wins_per_old_user() {
    let store = Store::open_in_memory().unwrap();
    store.put_peer(&user(1), &[1; 32], 0).unwrap();
    assert!(store.pending_rotation(&user(1)).unwrap().is_none());
    let first = rotation(2, "0000000000000002-000000");
    assert_eq!(
        store.put_pending_rotation(&first).unwrap(),
        PutOutcome::Stored
    );
    // Equal and older statements change nothing.
    let again = rotation(3, "0000000000000002-000000");
    assert_eq!(
        store.put_pending_rotation(&again).unwrap(),
        PutOutcome::Stale
    );
    let older = rotation(3, "0000000000000001-000000");
    assert_eq!(
        store.put_pending_rotation(&older).unwrap(),
        PutOutcome::Stale
    );
    assert_eq!(store.pending_rotation(&user(1)).unwrap(), Some(first));
    // A newer one naming another key replaces it.
    let newer = rotation(3, "0000000000000003-000000");
    assert_eq!(
        store.put_pending_rotation(&newer).unwrap(),
        PutOutcome::Stored
    );
    assert_eq!(store.pending_rotations().unwrap(), vec![newer]);
}

#[test]
fn a_pending_rotation_survives_a_reopen_and_can_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    let kept = rotation(2, "0000000000000002-000000");
    {
        let store = Store::open(&path).unwrap();
        store.put_peer(&user(1), &[1; 32], 0).unwrap();
        store.put_pending_rotation(&kept).unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.pending_rotation(&user(1)).unwrap(), Some(kept));
    assert!(store.remove_pending_rotation(&user(1)).unwrap());
    assert!(!store.remove_pending_rotation(&user(1)).unwrap());
    assert!(store.pending_rotations().unwrap().is_empty());
}

#[test]
fn a_rotation_of_an_unknown_user_is_not_kept() {
    let store = Store::open_in_memory().unwrap();
    let error = store
        .put_pending_rotation(&rotation(2, "0000000000000002-000000"))
        .unwrap_err();
    assert!(matches!(error, StoreError::NotFound { .. }));
    assert!(store.pending_rotations().unwrap().is_empty());
}
