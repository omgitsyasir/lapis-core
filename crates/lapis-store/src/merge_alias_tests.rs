use lapis_domain::{Hlc, OpChange};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::test_support::{all_ops, ops_json, remote_op};
use crate::{Store, StoreError};

const SMALL: &str = "00000000-0000-4000-8000-000000000001";
const BIG: &str = "00000000-0000-4000-8000-000000000002";

fn op(device: &str, wall: u64, entity: &str, field: &str, value: Value) -> Value {
    remote_op(
        device,
        Hlc::new(wall, 0),
        "game",
        entity,
        field,
        OpChange::Set(value),
    )
}

fn create(device: &str, wall: u64, id: &str, canonical: &str) -> Vec<Value> {
    vec![
        op(device, wall, id, "", json!({})),
        op(device, wall + 1, id, "/canonicalId", json!(canonical)),
        op(device, wall + 2, id, "/title", json!("T")),
    ]
}

fn alias_ops(store: &Store) -> Vec<Value> {
    all_ops(store)
        .into_iter()
        .filter(|l| l.op.kind == "alias")
        .map(|l| l.op.value.unwrap())
        .collect()
}

fn uuid(text: &str) -> Uuid {
    text.parse().unwrap()
}

#[test]
fn one_provider_id_on_two_records_aliases_the_larger_id_to_the_smaller() {
    let store = Store::open_in_memory().unwrap();
    let mut ops = create("b", 10, BIG, "steam:7");
    ops.extend(create("c", 20, SMALL, "STEAM:7"));

    let (_, report) = store.receive_batch(&ops).unwrap();

    assert_eq!(alias_ops(&store), [json!({"into": SMALL})]);
    assert_eq!(store.aliases().unwrap().get(&uuid(BIG)), Some(&uuid(SMALL)));
    assert_eq!(report.aliased, vec![(uuid(BIG), Some(uuid(SMALL)))]);
    // Both rows stay.
    assert!(store.game(uuid(BIG)).unwrap().is_some());
    assert!(store.game(uuid(SMALL)).unwrap().is_some());

    // Again changes nothing.
    store.receive_batch(&ops).unwrap();
    assert_eq!(alias_ops(&store).len(), 1);
}

#[test]
fn host_made_ids_never_alias() {
    let store = Store::open_in_memory().unwrap();
    let mut ops = create("b", 10, BIG, "local:same");
    ops.extend(create("b", 20, SMALL, "local:same"));
    ops.extend(create(
        "b",
        30,
        "00000000-0000-4000-8000-000000000003",
        "lapis-tree-v1:aa",
    ));
    ops.extend(create(
        "b",
        40,
        "00000000-0000-4000-8000-000000000004",
        "lapis-tree-v1:aa",
    ));

    store.receive_batch(&ops).unwrap();

    assert!(alias_ops(&store).is_empty());
    assert!(store.aliases().unwrap().is_empty());
}

#[test]
fn two_devices_that_both_detect_it_agree() {
    let one = Store::open_in_memory().unwrap();
    let two = Store::open_in_memory().unwrap();
    let mut ops = create("b", 10, BIG, "steam:7");
    ops.extend(create("c", 20, SMALL, "steam:7"));
    one.receive_batch(&ops).unwrap();
    two.receive_batch(&ops).unwrap();

    let from_one: Vec<Value> = ops_json(&one)
        .into_iter()
        .filter(|o| o["kind"] == "alias")
        .collect();
    let from_two: Vec<Value> = ops_json(&two)
        .into_iter()
        .filter(|o| o["kind"] == "alias")
        .collect();
    one.receive_batch(&from_two).unwrap();
    two.receive_batch(&from_one).unwrap();

    assert_eq!(one.aliases().unwrap(), two.aliases().unwrap());
    assert_eq!(one.aliases().unwrap().len(), 1);
}

#[test]
fn a_split_pair_is_never_merged_again_whatever_the_order() {
    let store = Store::open_in_memory().unwrap();
    let mut ops = create("b", 10, BIG, "steam:7");
    ops.extend(create("c", 20, SMALL, "steam:7"));
    store.receive_batch(&ops).unwrap();

    let survivor = store.split_alias(uuid(BIG)).unwrap();
    assert_eq!(survivor, uuid(SMALL));
    assert!(store.aliases().unwrap().is_empty());
    assert_eq!(
        alias_ops(&store).last(),
        Some(&json!({"into": null, "apartFrom": SMALL}))
    );

    let far = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap();
    let into = |wall: u64| {
        remote_op(
            "d",
            Hlc::new(wall, 1),
            "alias",
            BIG,
            "",
            OpChange::Set(json!({"into": SMALL})),
        )
    };
    store
        .receive_batch(&[into(far + 100_000), into(5)])
        .unwrap();
    assert!(store.aliases().unwrap().is_empty());

    // A new record with the same id does not re-merge the pair either.
    let third = "00000000-0000-4000-8000-000000000009";
    store
        .receive_batch(&create("e", far + 200_000, third, "steam:7"))
        .unwrap();
    assert_eq!(
        store.aliases().unwrap().get(&uuid(third)),
        Some(&uuid(SMALL))
    );
    assert!(!store.aliases().unwrap().contains_key(&uuid(BIG)));
}

#[test]
fn splitting_what_is_not_aliased_is_not_found() {
    let store = Store::open_in_memory().unwrap();
    let error = store.split_alias(Uuid::new_v4()).unwrap_err();
    assert!(matches!(error, StoreError::NotFound { .. }));
}
