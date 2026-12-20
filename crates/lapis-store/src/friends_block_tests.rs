//! The block of a friend record, the compare-and-set writes and fields of a newer build.

use lapis_domain::{
    FriendField, FriendState, Hlc, OpChange, OpKind, UserId, effective_friend_state,
};
use serde_json::{Value, json};

use crate::Store;
use crate::test_support::{ops_json, receive_unfiltered, remote_op};

fn user(n: u8) -> UserId {
    UserId::from_public_key(&[n; 32])
}

fn op(device: &str, wall: u64, entity: &str, change: OpChange) -> Value {
    remote_op(device, Hlc::new(wall, 0), "friend", entity, "", change)
}

fn state_of(store: &Store, user: &UserId) -> Option<FriendState> {
    effective_friend_state(&store.friend_fields(user).unwrap())
}

fn set(store: &Store, user: &UserId, field: FriendField, value: Value) {
    let change = [(field, Some(value))];
    store.write_friend_fields(user, &change).unwrap();
}

#[test]
fn a_block_outlives_a_later_state_write_and_a_removal_in_either_order() {
    let id = user(1);
    let entity = |field: FriendField| field.entity(&id);
    let block = op(
        "a",
        10,
        &entity(FriendField::Blocked),
        OpChange::Set(json!(true)),
    );
    // A device that had not seen the block: a later state, then a later removal.
    let later = op(
        "b",
        30,
        &entity(FriendField::State),
        OpChange::Set(json!("friend")),
    );
    let removal: Vec<Value> = (40..)
        .zip(FriendField::ALL)
        .filter(|(_, field)| !field.kept_by_removal())
        .map(|(wall, field)| op("c", wall, &entity(field), OpChange::Tombstone))
        .collect();
    for ops in [[block.clone(), later.clone()], [later, block]] {
        let store = Store::open_in_memory().unwrap();
        for one in &ops {
            receive_unfiltered(&store, std::slice::from_ref(one));
        }
        assert_eq!(state_of(&store, &id), Some(FriendState::Blocked));
        receive_unfiltered(&store, &removal);
        assert_eq!(state_of(&store, &id), Some(FriendState::Blocked));
    }
}

#[test]
fn removal_keeps_blocked_and_deferred_until_an_unblock() {
    let (store, id) = (Store::open_in_memory().unwrap(), user(1));
    set(&store, &id, FriendField::State, json!("friend"));
    set(&store, &id, FriendField::Blocked, json!(true));
    set(&store, &id, FriendField::DeferredUntilMs, json!(99));
    let put_off = json!([{ "kind": "server", "id": "t1" }]);
    set(&store, &id, FriendField::DeferredTransports, put_off);
    set(&store, &id, FriendField::HelloAtMs, json!(7));
    set(&store, &id, FriendField::RotatedAtMs, json!(8));
    store.remove_friend_record(&id).unwrap();
    let kept = store.friend_fields(&id).unwrap();
    let expected = [
        FriendField::Blocked,
        FriendField::DeferredUntilMs,
        FriendField::DeferredTransports,
        FriendField::HelloAtMs,
        FriendField::RotatedAtMs,
    ];
    assert_eq!(kept.keys().copied().collect::<Vec<_>>(), expected);
    // Nothing else is held, so removing again writes nothing.
    let before = store.newest_op_seq().unwrap();
    store.remove_friend_record(&id).unwrap();
    assert_eq!(store.newest_op_seq().unwrap(), before);
    store.unblock_friend(&id).unwrap();
    assert!(store.friend_fields(&id).unwrap().is_empty());
}

#[test]
fn a_write_expecting_an_older_state_writes_nothing() {
    let (store, id) = (Store::open_in_memory().unwrap(), user(1));
    let friend = [(FriendField::State, Some(json!("friend")))];
    let invite = || {
        let change = OpChange::Set(json!({}));
        Some((OpKind::Invite, "i".to_owned(), change))
    };
    // Read as a friend, removed since.
    let held = Some(FriendState::Friend);
    let written = store.write_friend_fields_if(&id, held, &friend, invite());
    assert!(!written.unwrap());
    // Read as unknown, blocked since.
    set(&store, &id, FriendField::Blocked, json!(true));
    let before = store.newest_op_seq().unwrap();
    let written = store.write_friend_fields_if(&id, None, &friend, invite());
    assert!(!written.unwrap());
    assert_eq!(store.newest_op_seq().unwrap(), before);
    let held = Some(FriendState::Blocked);
    let written = store.write_friend_fields_if(&id, held, &friend, invite());
    assert!(written.unwrap());
    assert_eq!(store.identity_ops(OpKind::Invite).unwrap().len(), 1);
}

#[test]
fn a_refused_invite_op_takes_the_fields_with_it() {
    let (store, id) = (Store::open_in_memory().unwrap(), user(1));
    store
        .lock()
        .execute_batch(
            "CREATE TRIGGER no_invite BEFORE INSERT ON sync_ops WHEN NEW.kind = 'invite'
             BEGIN SELECT RAISE(ABORT, 'no'); END",
        )
        .unwrap();
    let friend = [(FriendField::State, Some(json!("friend")))];
    let change = OpChange::Set(json!({}));
    let invite = Some((OpKind::Invite, "i".to_owned(), change));
    assert!(
        store
            .write_friend_fields_if(&id, None, &friend, invite)
            .is_err()
    );
    assert!(store.friend_fields(&id).unwrap().is_empty());
    assert_eq!(store.newest_op_seq().unwrap(), 0);
}

#[test]
fn rekey_keeps_a_block_on_the_new_id() {
    let (store, old, new) = (Store::open_in_memory().unwrap(), user(1), user(2));
    set(&store, &old, FriendField::State, json!("friend"));
    set(&store, &old, FriendField::Nickname, json!("Bo"));
    let token = json!({"tokenId": "0a".repeat(16)});
    set(&store, &old, FriendField::TokenForThem, token);
    set(&store, &new, FriendField::Blocked, json!(true));

    assert!(store.rekey_friend(&old, &new, &[]).unwrap());

    assert_eq!(state_of(&store, &new), Some(FriendState::Blocked));
    let fields = store.friend_fields(&new).unwrap();
    assert_eq!(fields[&FriendField::Nickname], json!("Bo"));
    assert!(!fields.contains_key(&FriendField::TokenForThem));
    assert!(store.friend_fields(&old).unwrap().is_empty());
    let other = Store::open_in_memory().unwrap();
    receive_unfiltered(&other, &ops_json(&store));
    assert_eq!(state_of(&other, &new), Some(FriendState::Blocked));
}

#[test]
fn an_unknown_friend_field_is_held_back() {
    let (store, id) = (Store::open_in_memory().unwrap(), user(1));
    let entity = format!("{id}/colour");
    let newer = op("b", 1, &entity, OpChange::Set(json!("red")));
    let nobody = op("b", 2, "someone/colour", OpChange::Set(json!("red")));
    let report = receive_unfiltered(&store, &[newer, nobody]);
    assert_eq!(report.deferred, 1);
    assert_eq!(report.invalid.len(), 1);
    assert!(store.friend_records().unwrap().is_empty());
}
