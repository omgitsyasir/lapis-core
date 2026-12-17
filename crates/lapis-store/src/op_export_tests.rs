use lapis_domain::{FriendField, Hlc, OpChange, OpKind, UserId, VersionVector};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::Store;
use crate::test_support::{game, ops_json, remote_op};

fn many(store: &Store, count: u64) {
    let ops: Vec<Value> = (0..count)
        .map(|n| {
            let device = if n % 2 == 0 { "a" } else { "b" };
            remote_op(
                device,
                Hlc::new(100 + n, 0),
                "game",
                &Uuid::new_v4().to_string(),
                "",
                OpChange::Set(json!({})),
            )
        })
        .collect();
    store.receive_batch(&ops).unwrap();
}

#[test]
fn exporting_from_nothing_returns_everything() {
    let store = Store::open_in_memory().unwrap();
    store.upsert_game(&game(1)).unwrap();
    many(&store, 4);

    let batch = store.export_changes(&VersionVector::new(), 2000).unwrap();

    assert_eq!(batch.ops.len(), ops_json(&store).len());
    assert!(!batch.more);
    assert_eq!(batch.schema, 1);
    assert!(batch.next.contains_key("a") && batch.next.contains_key("b"));
    assert_eq!(batch.check(), Ok(()));
}

#[test]
fn a_small_limit_pages_without_gaps_or_repeats() {
    let store = Store::open_in_memory().unwrap();
    many(&store, 7);
    let total = ops_json(&store).len();

    let mut since = VersionVector::new();
    let mut seen = Vec::new();
    for _ in 0..20 {
        let batch = store.export_changes(&since, 3).unwrap();
        assert!(batch.ops.len() <= 3);
        seen.extend(
            batch
                .ops
                .iter()
                .map(|op| op["opId"].as_str().unwrap().to_owned()),
        );
        since = batch.next;
        if !batch.more {
            break;
        }
    }
    let mut sorted = seen.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!((seen.len(), sorted.len()), (total, total));
    let again = store.export_changes(&since, 3).unwrap();
    assert!(again.ops.is_empty() && !again.more);
}

#[test]
fn since_hides_what_the_other_side_has() {
    let store = Store::open_in_memory().unwrap();
    many(&store, 4);
    let mut since = VersionVector::new();
    since.insert("a".into(), Hlc::new(102, 0).to_string());

    let batch = store.export_changes(&since, 2000).unwrap();

    let a: Vec<&str> = batch
        .ops
        .iter()
        .filter(|o| o["deviceId"] == "a")
        .map(|o| o["hlc"].as_str().unwrap())
        .collect();
    assert!(a.is_empty());
    assert!(batch.ops.iter().any(|o| o["deviceId"] == "b"));
}

#[test]
fn an_exported_batch_gives_another_store_the_same_ops() {
    let (one, two) = (
        Store::open_in_memory().unwrap(),
        Store::open_in_memory().unwrap(),
    );
    one.upsert_game(&game(5)).unwrap();
    many(&one, 3);
    let batch = one.export_changes(&VersionVector::new(), 2000).unwrap();

    let (received, _) = two.receive_from(Some("hub"), &batch.ops).unwrap();

    assert_eq!(received.stored.len(), batch.ops.len());
    let relayed = two.export_changes(&VersionVector::new(), 2000).unwrap();
    assert_eq!(relayed.ops.len(), batch.ops.len());
    for op in &batch.ops {
        assert!(relayed.ops.contains(op));
    }
}

#[test]
fn unknown_kinds_and_members_travel_unchanged() {
    let store = Store::open_in_memory().unwrap();
    let mut op = remote_op(
        "z",
        Hlc::new(9, 0),
        "hologram",
        "e",
        "",
        OpChange::Set(json!({"x": [1]})),
    );
    op["schema"] = json!(7);
    op["future"] = json!({"k": true});
    store.append_received(&[op.clone()]).unwrap();

    let batch = store.export_changes(&VersionVector::new(), 10).unwrap();

    assert_eq!(batch.ops, vec![op]);
}

#[test]
fn ops_of_datasets_that_are_not_synced_are_not_exported() {
    let store = Store::open_in_memory().unwrap();
    let user = UserId::from_public_key(&[1; 32]);
    let record = OpChange::Set(json!({}));
    store
        .write_identity_op(OpKind::UserKey, user.as_str(), record)
        .unwrap();
    let nickname = [(FriendField::Nickname, Some(json!("Ada")))];
    store.write_friend_fields(&user, &nickname).unwrap();
    store.upsert_game(&game(1)).unwrap();

    let batch = store.export_changes(&VersionVector::new(), 2000).unwrap();

    let kinds: Vec<&str> = batch
        .ops
        .iter()
        .filter_map(|op| op["kind"].as_str())
        .collect();
    assert!(kinds.contains(&"game"), "{kinds:?}");
    assert!(!kinds.contains(&"userKey") && !kinds.contains(&"friend"));
    assert!(!batch.more);
    // Nothing of them is counted as sent either.
    assert_eq!(batch.ops.len(), ops_json(&store).len() - 2);
}
