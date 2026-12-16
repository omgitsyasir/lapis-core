use lapis_domain::SaveLineageEntry;
use serde_json::json;
use uuid::Uuid;

use crate::test_support::{all_ops, at, game, ops_after, pair};
use crate::{LoggedOp, Store, StoreError};

fn store() -> Store {
    Store::open_in_memory_as(Some("pc")).unwrap()
}

fn hex(c: char) -> String {
    c.to_string().repeat(64)
}

fn entry(game_id: Uuid, save_id: &str, parent: Option<&str>, second: u32) -> SaveLineageEntry {
    SaveLineageEntry {
        game_id,
        provider: "local".into(),
        save_id: save_id.into(),
        parent_save_id: parent.map(str::to_owned),
        device_id: Some("pc".into()),
        saved_at: at(second),
        recorded_at: at(second),
        size_bytes: Some(10),
        ..Default::default()
    }
}

fn of_kind(store: &Store, kind: &str) -> Vec<LoggedOp> {
    all_ops(store)
        .into_iter()
        .filter(|l| l.op.kind == kind)
        .collect()
}

fn node_of(store: &Store, save_id: &str) -> Option<String> {
    store
        .lock()
        .query_row(
            "SELECT node_id FROM save_lineage WHERE save_id = ?1 ORDER BY seq LIMIT 1",
            [save_id],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn a_local_save_appends_its_node_and_head_with_its_row() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    let before = store.newest_op_seq().unwrap();

    assert!(
        store
            .append_local_save(&entry(id, "a", None, 1), &hex('1'))
            .unwrap()
    );

    let ops = ops_after(&store, before);
    assert_eq!(ops, [pair("saveNode", ""), pair("saveHead", "")]);
    let node = node_of(&store, "a").unwrap();
    let nodes = of_kind(&store, "saveNode");
    assert_eq!(nodes[0].op.entity, node);
    let value = nodes[0].op.value.clone().unwrap();
    assert_eq!(value["gameId"], id.to_string());
    assert_eq!(value["manifest"], hex('1'));
    assert_eq!(value["parents"], json!([]));
    assert_eq!(value["deviceId"], "pc");
    assert_eq!(value["sizeBytes"], 10);
    assert_eq!(value["reason"], serde_json::Value::Null);
    assert_eq!(value["playtimeSeconds"], 0);
    let heads = of_kind(&store, "saveHead");
    assert_eq!(heads[0].op.entity, format!("{id}/pc"));
    assert_eq!(heads[0].op.value, Some(json!({"node": node})));
    let manifest: Option<String> = store
        .lock()
        .query_row("SELECT manifest FROM save_lineage", [], |r| r.get(0))
        .unwrap();
    assert_eq!(manifest, Some(hex('1')));
}

#[test]
fn the_next_save_descends_from_the_first_and_moves_the_head() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    store
        .append_local_save(&entry(id, "a", None, 1), &hex('1'))
        .unwrap();
    store
        .append_local_save(&entry(id, "b", Some("a"), 2), &hex('2'))
        .unwrap();

    let (a, b) = (node_of(&store, "a").unwrap(), node_of(&store, "b").unwrap());
    let nodes = of_kind(&store, "saveNode");
    assert_eq!(nodes[1].op.entity, b);
    assert_eq!(nodes[1].op.value.as_ref().unwrap()["parents"], json!([a]));
    let heads = of_kind(&store, "saveHead");
    assert_eq!(heads.len(), 2);
    assert_eq!(heads[1].op.value, Some(json!({"node": b})));
}

#[test]
fn playtime_and_reason_come_from_the_store_and_the_row() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    store
        .lock()
        .execute(
            "INSERT INTO playtime_totals (game_id, device_id, seconds, sessions)
             VALUES (?1, (SELECT device_id FROM sync_clock), 3600, 2)",
            [id.to_string()],
        )
        .unwrap();
    let pinned = SaveLineageEntry {
        reason: Some("preUpdate".into()),
        ..entry(id, "a", None, 1)
    };
    store.append_local_save(&pinned, &hex('1')).unwrap();

    let value = of_kind(&store, "saveNode")[0].op.value.clone().unwrap();
    assert_eq!(value["playtimeSeconds"], 3600);
    assert_eq!(value["reason"], "preUpdate");
}

#[test]
fn a_save_the_head_already_has_appends_nothing() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    let first = entry(id, "a", None, 1);
    store.append_local_save(&first, &hex('1')).unwrap();
    let before = store.newest_op_seq().unwrap();

    assert!(!store.append_local_save(&first, &hex('1')).unwrap());

    assert_eq!(store.newest_op_seq().unwrap(), before);
}

#[test]
fn rows_of_other_devices_and_providers_get_no_node() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    let before = store.newest_op_seq().unwrap();
    let deck = SaveLineageEntry {
        device_id: Some("deck".into()),
        ..entry(id, "a", None, 1)
    };
    let remote = SaveLineageEntry {
        provider: "lapis-server".into(),
        ..entry(id, "b", None, 2)
    };
    let nameless = SaveLineageEntry {
        device_id: None,
        ..entry(id, "c", None, 3)
    };

    for other in [deck, remote, nameless] {
        assert!(store.append_local_save(&other, &hex('1')).unwrap());
    }

    assert_eq!(store.newest_op_seq().unwrap(), before);
    let nodes: i64 = store
        .lock()
        .query_row(
            "SELECT count(*) FROM save_lineage WHERE node_id IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(nodes, 0);
}

#[test]
fn a_manifest_that_is_not_a_blob_name_fails_the_whole_save() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();

    let result = store.append_local_save(&entry(id, "a", None, 1), "nope");

    assert!(matches!(result, Err(StoreError::InvalidBlob(_))));
    assert!(store.save_history(id, 10).unwrap().is_empty());
}

#[test]
fn a_label_is_one_op_per_node_and_only_when_it_changes() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    store
        .append_local_save(&entry(id, "a", None, 1), &hex('1'))
        .unwrap();
    store
        .append_local_save(&entry(id, "b", Some("a"), 2), &hex('2'))
        .unwrap();
    // Restoring `a` records it again, as a node of its own.
    store
        .append_local_save(&entry(id, "a", Some("b"), 3), &hex('1'))
        .unwrap();
    assert_eq!(of_kind(&store, "saveNode").len(), 3);

    store.set_save_label(id, "a", Some("boss")).unwrap();
    let labels = of_kind(&store, "saveLabel");
    assert_eq!(labels.len(), 2);
    assert_eq!(labels[0].op.value, Some(json!({"label": "boss"})));
    assert_ne!(labels[0].op.entity, labels[1].op.entity);

    store.set_save_label(id, "a", Some("boss")).unwrap();
    assert_eq!(of_kind(&store, "saveLabel").len(), 2);

    store.set_save_label(id, "a", None).unwrap();
    let labels = of_kind(&store, "saveLabel");
    assert_eq!(labels.len(), 4);
    assert_eq!(labels[3].op.value, Some(json!({"label": null})));

    // Clearing a name that was never set says nothing.
    store.set_save_label(id, "b", None).unwrap();
    assert_eq!(of_kind(&store, "saveLabel").len(), 4);
}

#[test]
fn a_label_a_row_carries_over_is_sent_with_its_node() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    store
        .append_local_save(&entry(id, "a", None, 1), &hex('1'))
        .unwrap();
    store.set_save_label(id, "a", Some("boss")).unwrap();
    store
        .append_local_save(&entry(id, "b", Some("a"), 2), &hex('2'))
        .unwrap();
    store
        .append_local_save(&entry(id, "a", Some("b"), 3), &hex('1'))
        .unwrap();

    let labels = of_kind(&store, "saveLabel");
    assert_eq!(labels.len(), 2);
    let newest = node_of_row(&store, 3);
    assert_eq!(labels[1].op.entity, newest);
}

fn node_of_row(store: &Store, seq: i64) -> String {
    store
        .lock()
        .query_row(
            "SELECT node_id FROM save_lineage WHERE seq = ?1",
            [seq],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn a_reason_changes_no_node() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    store
        .append_local_save(&entry(id, "a", None, 1), &hex('1'))
        .unwrap();
    let before = store.newest_op_seq().unwrap();

    store.set_save_reason(id, "a", Some("preUpdate")).unwrap();

    assert_eq!(store.newest_op_seq().unwrap(), before);
}

#[test]
fn older_history_becomes_nodes_with_parents_and_one_head() {
    let store = store();
    let id = store.upsert_game(&game(70)).unwrap();
    for e in [
        entry(id, "a", None, 1),
        entry(id, "b", Some("a"), 2),
        entry(id, "c", Some("b"), 3),
    ] {
        assert!(store.append_save(&e).unwrap());
    }
    store.set_save_label(id, "b", Some("mid")).unwrap();
    let before = store.newest_op_seq().unwrap();

    let waiting = store.saves_without_node().unwrap();
    let order: Vec<&str> = waiting.iter().map(|(_, e)| e.save_id.as_str()).collect();
    assert_eq!(order, ["a", "b", "c"]);
    for (index, (seq, _)) in waiting.iter().enumerate() {
        let manifest = hex(char::from(b'1' + index as u8));
        assert!(store.attach_save_node(*seq, &manifest).unwrap().is_some());
    }

    assert!(store.saves_without_node().unwrap().is_empty());
    let nodes = of_kind(&store, "saveNode");
    assert_eq!(nodes.len(), 3);
    let (a, b, c) = (
        node_of(&store, "a").unwrap(),
        node_of(&store, "b").unwrap(),
        node_of(&store, "c").unwrap(),
    );
    assert_eq!(nodes[0].op.value.as_ref().unwrap()["parents"], json!([]));
    assert_eq!(nodes[1].op.value.as_ref().unwrap()["parents"], json!([a]));
    assert_eq!(nodes[2].op.value.as_ref().unwrap()["parents"], json!([b]));
    let heads = of_kind(&store, "saveHead");
    assert_eq!(heads.len(), 1);
    assert_eq!(heads[0].op.value, Some(json!({"node": c})));
    let labels = of_kind(&store, "saveLabel");
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].op.entity, b);
    assert_eq!(ops_after(&store, before).len(), 5);

    // Done once: attaching again changes nothing.
    let again = store.attach_save_node(1, &hex('9')).unwrap();
    assert_eq!(again, Some(a));
    assert_eq!(ops_after(&store, before).len(), 5);
}
