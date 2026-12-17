use lapis_domain::{FriendField, Hlc, KIND_DEVICE_LIST, OpChange, OpKind, SignedEnvelope, UserId};
use serde_json::{Value, json};

use crate::Store;
use crate::test_support::{all_ops, ops_json, receive_unfiltered, remote_op};

fn user(n: u8) -> UserId {
    UserId::from_public_key(&[n; 32])
}

fn friend_op(device: &str, wall: u64, field: FriendField, value: Value) -> Value {
    let entity = field.entity(&user(1));
    let change = OpChange::Set(value);
    remote_op(device, Hlc::new(wall, 0), "friend", &entity, "", change)
}

fn gone(device: &str, wall: u64, field: FriendField) -> Value {
    let entity = field.entity(&user(1));
    let at = Hlc::new(wall, 0);
    remote_op(device, at, "friend", &entity, "", OpChange::Tombstone)
}

fn device_list() -> Value {
    serde_json::to_value(SignedEnvelope::new(
        KIND_DEVICE_LIST,
        user(1),
        b"{}",
        &[0; 64],
    ))
    .unwrap()
}

/// Two devices change the nickname and the state at once; each field has its own winner.
fn concurrent() -> Vec<Value> {
    use FriendField::{AddedAtMs, Nickname, State};
    vec![
        friend_op("a", 10, AddedAtMs, json!(7)),
        friend_op("a", 20, State, json!("friend")),
        friend_op("a", 40, Nickname, json!("newer name")),
        friend_op("b", 30, State, json!("incoming")),
        friend_op("b", 25, Nickname, json!("older name")),
    ]
}

#[test]
fn friend_fields_apply_last_writer_wins_per_field_in_any_order() {
    let forward = concurrent();
    let mut backward = forward.clone();
    backward.reverse();
    for ops in [forward, backward] {
        let store = Store::open_in_memory().unwrap();
        for op in &ops {
            receive_unfiltered(&store, std::slice::from_ref(op));
        }
        let fields = store.friend_fields(&user(1)).unwrap();
        assert_eq!(fields[&FriendField::State], json!("incoming"));
        assert_eq!(fields[&FriendField::Nickname], json!("newer name"));
        assert_eq!(fields[&FriendField::AddedAtMs], json!(7));
        assert_eq!(fields.len(), 3);
    }
}

#[test]
fn received_friend_ops_report_the_users_they_changed() {
    let store = Store::open_in_memory().unwrap();
    let report = receive_unfiltered(&store, &concurrent());
    assert_eq!(report.applied, 5);
    assert_eq!(report.friends_changed, [user(1)].into());
    assert!(!report.identity_changed && !report.friend_signed_changed);
    // An older op changes nothing.
    let stale = friend_op("c", 5, FriendField::State, json!("incoming"));
    let report = receive_unfiltered(&store, &[stale]);
    assert_eq!(report.applied, 1);
    assert!(report.friends_changed.is_empty());
}

#[test]
fn tombstones_of_all_fields_remove_the_record() {
    let store = Store::open_in_memory().unwrap();
    receive_unfiltered(&store, &concurrent());
    // Each op needs a clock of its own: the op id is made of it.
    let ops: Vec<Value> = (50..)
        .zip(FriendField::ALL)
        .map(|(wall, field)| gone("b", wall, field))
        .collect();
    let report = receive_unfiltered(&store, &ops);
    assert_eq!(report.friends_changed, [user(1)].into());
    assert!(store.friend_records().unwrap().is_empty());
}

#[test]
fn a_local_removal_tombstones_every_field_and_beats_an_older_write_elsewhere() {
    let store = Store::open_in_memory().unwrap();
    store
        .write_friend_fields(&user(1), &[(FriendField::State, Some(json!("friend")))])
        .unwrap();
    store.remove_friend_record(&user(1)).unwrap();
    assert!(store.friend_fields(&user(1)).unwrap().is_empty());
    let ops = all_ops(&store);
    let tombstones = ops.iter().filter(|o| o.op.tombstone == Some(true)).count();
    let removable = FriendField::ALL.iter().filter(|f| !f.kept_by_removal());
    assert_eq!(tombstones, removable.count());
    // A nickname another device set before the removal does not come back.
    let late = friend_op("b", 1, FriendField::Nickname, json!("x"));
    receive_unfiltered(&store, &[late]);
    assert!(store.friend_records().unwrap().is_empty());
    // Removing what is not there writes nothing.
    let before = store.newest_op_seq().unwrap();
    store.remove_friend_record(&user(2)).unwrap();
    assert_eq!(store.newest_op_seq().unwrap(), before);
}

#[test]
fn local_writes_reach_another_device_and_an_unchanged_one_appends_nothing() {
    let a = Store::open_in_memory().unwrap();
    let changes = [
        (FriendField::State, Some(json!("outgoing"))),
        (FriendField::DeviceList, Some(device_list())),
        (FriendField::Nickname, None),
    ];
    a.write_friend_fields(&user(1), &changes).unwrap();
    assert_eq!(a.newest_op_seq().unwrap(), 2);
    a.write_friend_fields(&user(1), &changes).unwrap();
    assert_eq!(a.newest_op_seq().unwrap(), 2);

    let b = Store::open_in_memory().unwrap();
    receive_unfiltered(&b, &ops_json(&a));
    assert_eq!(b.friend_records().unwrap(), a.friend_records().unwrap());
}

#[test]
fn a_value_without_the_field_s_shape_is_refused_whole() {
    let store = Store::open_in_memory().unwrap();
    let changes = [
        (FriendField::Nickname, Some(json!("ok"))),
        (FriendField::State, Some(json!("none"))),
    ];
    assert!(store.write_friend_fields(&user(1), &changes).is_err());
    assert_eq!(store.newest_op_seq().unwrap(), 0);
    // Received, such an op is invalid and never applied.
    let bad = friend_op("b", 1, FriendField::State, json!("none"));
    let report = receive_unfiltered(&store, &[bad]);
    assert_eq!((report.applied, report.invalid.len()), (0, 1));
    assert!(store.friend_records().unwrap().is_empty());
}

#[test]
fn rekey_moves_all_fields_to_the_new_user() {
    let store = Store::open_in_memory().unwrap();
    receive_unfiltered(&store, &concurrent());
    let before = store.friend_fields(&user(1)).unwrap();
    assert!(store.rekey_friend(&user(1), &user(2), &[]).unwrap());
    assert_eq!(store.friend_fields(&user(2)).unwrap(), before);
    assert_eq!(
        store.friend_records().unwrap().keys().collect::<Vec<_>>(),
        vec![&user(2)]
    );
    assert!(!store.rekey_friend(&user(1), &user(2), &[]).unwrap());
    assert!(!store.rekey_friend(&user(2), &user(2), &[]).unwrap());
    // A dropped field does not come along.
    let drop = [FriendField::Nickname];
    assert!(store.rekey_friend(&user(2), &user(3), &drop).unwrap());
    let moved = store.friend_fields(&user(3)).unwrap();
    assert_eq!(moved.len(), before.len() - 1);
    assert!(!moved.contains_key(&FriendField::Nickname));
    // The move travels to another device.
    let other = Store::open_in_memory().unwrap();
    receive_unfiltered(&other, &ops_json(&store));
    assert_eq!(
        other.friend_records().unwrap(),
        store.friend_records().unwrap()
    );
}

#[test]
fn signed_friend_kinds_are_kept_like_identity_ops_and_never_removed() {
    let store = Store::open_in_memory().unwrap();
    for kind in [OpKind::FriendToken, OpKind::Invite, OpKind::RevokedTokens] {
        store
            .write_identity_op(kind, "e", OpChange::Set(json!({})))
            .unwrap();
        assert!(
            store
                .write_identity_op(kind, "e", OpChange::Tombstone)
                .is_err()
        );
        assert_eq!(store.identity_ops(kind).unwrap().len(), 1);
        let at = Hlc::new(9, 0);
        let removal = remote_op("b", at, kind.as_str(), "e", "", OpChange::Tombstone);
        let report = receive_unfiltered(&store, &[removal]);
        assert_eq!(report.invalid.len(), 1, "{}", kind.as_str());
        assert!(store.identity_ops(kind).unwrap()[0].value.is_some());
    }
    assert!(
        store
            .write_identity_op(OpKind::Friend, "e", OpChange::Set(json!(1)))
            .is_err()
    );
    let change = OpChange::Set(json!({}));
    let theirs = remote_op("b", Hlc::new(1, 0), "invite", "f", "", change);
    let report = receive_unfiltered(&store, &[theirs]);
    assert!(report.friend_signed_changed && !report.identity_changed);
}
