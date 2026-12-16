use lapis_domain::{HeadsOutcome, Hlc, OpChange, SaveLineageEntry, save_node_id};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::Store;
use crate::test_support::{all_ops, at, game, remote_op};

fn hex(c: char) -> String {
    c.to_string().repeat(64)
}

fn op(device: &str, wall: u64, kind: &str, entity: &str, value: Value) -> Value {
    remote_op(
        device,
        Hlc::new(wall, 0),
        kind,
        entity,
        "",
        OpChange::Set(value),
    )
}

/// A `saveNode` op by `device` and the node's id.
fn node(device: &str, wall: u64, id: Uuid, manifest: char, parents: &[&str]) -> (String, Value) {
    let parents: Vec<String> = parents.iter().map(|p| (*p).to_owned()).collect();
    let name = save_node_id(&id, &hex(manifest), &parents);
    let value = json!({
        "gameId": id.to_string(), "parents": parents, "manifest": hex(manifest),
        "deviceId": device, "savedAt": "2026-01-01T00:00:00Z", "sizeBytes": 1,
        "playtimeSeconds": 0, "reason": null,
    });
    let op = op(device, wall, "saveNode", &name, value);
    (name, op)
}

fn head(device: &str, wall: u64, id: Uuid, node: &str) -> Value {
    op(
        device,
        wall,
        "saveHead",
        &format!("{id}/{device}"),
        json!({"node": node}),
    )
}

fn record(id: Uuid) -> Vec<Value> {
    let entity = id.to_string();
    let game = |wall, field: &str, value| {
        remote_op(
            "z",
            Hlc::new(wall, 0),
            "game",
            &entity,
            field,
            OpChange::Set(value),
        )
    };
    vec![
        game(1, "", json!({})),
        game(2, "/canonicalId", json!("steam:1")),
        game(3, "/title", json!("One")),
    ]
}

fn store_with_game() -> (Store, Uuid) {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let id = Uuid::new_v4();
    store.receive_batch(&record(id)).unwrap();
    (store, id)
}

/// Two devices that both saved on top of one root.
fn diverged(id: Uuid) -> (Vec<Value>, String, String, String) {
    let (root, root_op) = node("a", 10, id, '0', &[]);
    let (left, left_op) = node("a", 11, id, '1', &[&root]);
    let (right, right_op) = node("b", 11, id, '2', &[&root]);
    let ops = vec![
        root_op,
        left_op,
        right_op,
        head("a", 12, id, &left),
        head("b", 12, id, &right),
    ];
    (ops, root, left, right)
}

#[test]
fn divergent_heads_make_one_conflict_reported_once() {
    let (store, id) = store_with_game();
    let (ops, _, left, right) = diverged(id);

    let (_, report) = store.receive_batch(&ops).unwrap();
    assert_eq!(report.conflicts_detected.len(), 1);
    assert!(report.fast_forwards.is_empty());

    let conflicts = store.save_conflicts(Some(id)).unwrap();
    assert_eq!(conflicts.len(), 1);
    let mut want = vec![left, right];
    want.sort();
    assert_eq!(conflicts[0].heads, want);
    assert_eq!(conflicts[0].id, report.conflicts_detected[0]);
    assert!(matches!(
        store.save_merge_state(id).unwrap(),
        HeadsOutcome::Conflict { .. }
    ));

    let again = store.apply_pending().unwrap();
    assert!(again.conflicts_detected.is_empty());
    assert_eq!(store.save_conflicts(None).unwrap().len(), 1);
    assert!(
        store
            .save_conflicts(Some(Uuid::new_v4()))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_merge_node_with_both_heads_as_parents_clears_the_conflict() {
    let (store, id) = store_with_game();
    let (ops, _, left, right) = diverged(id);
    store.receive_batch(&ops).unwrap();
    let conflict = store.save_conflicts(None).unwrap()[0].id.clone();

    let (merged, merge_op) = node("a", 20, id, '3', &[&left, &right]);
    let (_, report) = store
        .receive_batch(&[merge_op, head("a", 21, id, &merged)])
        .unwrap();

    assert_eq!(report.conflicts_cleared, vec![conflict]);
    assert!(store.save_conflicts(None).unwrap().is_empty());
    // b still stands on its own head, which the merge contains: b can follow.
    assert_eq!(report.fast_forwards.len(), 1);
    assert_eq!(report.fast_forwards[0].node, merged);
}

#[test]
fn a_head_waits_for_its_ancestry_and_makes_no_conflict_meanwhile() {
    let (store, id) = store_with_game();
    let (ops, root, _, _) = diverged(id);
    // Everything but the root node.
    let without_root: Vec<Value> = ops
        .iter()
        .filter(|op| op["entity"] != json!(root))
        .cloned()
        .collect();

    let (_, report) = store.receive_batch(&without_root).unwrap();
    assert!(report.conflicts_detected.is_empty());
    assert_eq!(report.deferred, 2);
    assert!(store.save_conflicts(None).unwrap().is_empty());
    assert!(matches!(
        store.save_merge_state(id).unwrap(),
        HeadsOutcome::Waiting { .. }
    ));

    let root_op = ops.iter().find(|op| op["entity"] == json!(root)).unwrap();
    let (_, report) = store.receive_batch(std::slice::from_ref(root_op)).unwrap();
    assert_eq!(report.conflicts_detected.len(), 1);
    assert_eq!(report.deferred, 0);
}

#[test]
fn heads_of_a_game_not_stored_here_wait_for_its_record() {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let id = Uuid::new_v4();
    let (ops, ..) = diverged(id);
    let (_, report) = store.receive_batch(&ops).unwrap();
    assert!(report.conflicts_detected.is_empty());
    assert_eq!(report.deferred, 2);

    let (_, report) = store.receive_batch(&record(id)).unwrap();
    assert_eq!(report.conflicts_detected.len(), 1);
}

fn entry(game_id: Uuid, save_id: &str, second: u32) -> SaveLineageEntry {
    SaveLineageEntry {
        game_id,
        provider: "local".into(),
        save_id: save_id.into(),
        device_id: Some("pc".into()),
        saved_at: at(second),
        recorded_at: at(second),
        ..Default::default()
    }
}

#[test]
fn a_head_that_descends_from_ours_is_a_fast_forward_candidate() {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let id = store.upsert_game(&game(5)).unwrap();
    store
        .append_local_save(&entry(id, "a", 1), &hex('1'))
        .unwrap();
    let own = store.save_head(id).unwrap().unwrap();
    let own_node = all_ops(&store)
        .into_iter()
        .find(|logged| logged.op.kind == "saveNode")
        .unwrap()
        .op
        .entity;
    assert_eq!(own.save_id, "a");

    let (next, next_op) = node("b", 50, id, '9', &[&own_node]);
    let before = all_ops(&store).len();
    let (_, report) = store
        .receive_batch(&[next_op, head("b", 51, id, &next)])
        .unwrap();

    assert!(report.conflicts_detected.is_empty());
    assert_eq!(report.fast_forwards.len(), 1);
    assert_eq!(report.fast_forwards[0].node, next);
    assert_eq!(report.fast_forwards[0].own_head, Some(own_node));
    // Nothing restored, nothing resolved, nothing echoed.
    assert_eq!(all_ops(&store).len(), before + 2);
    assert_eq!(store.save_head(id).unwrap().unwrap().save_id, "a");
}

#[test]
fn refresh_after_a_local_save_finds_the_conflict_it_makes() {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let id = store.upsert_game(&game(5)).unwrap();
    store
        .append_local_save(&entry(id, "a", 1), &hex('1'))
        .unwrap();
    let own_node = all_ops(&store)
        .into_iter()
        .find(|logged| logged.op.kind == "saveNode")
        .unwrap()
        .op
        .entity;
    // The other device built on the same save; the local one saves again on top of it too.
    let (other, other_op) = node("b", 50, id, '9', &[&own_node]);
    store
        .receive_batch(&[other_op, head("b", 51, id, &other)])
        .unwrap();
    assert!(store.save_conflicts(None).unwrap().is_empty());

    store
        .append_local_save(&entry(id, "b", 30), &hex('2'))
        .unwrap();
    // The new local head is not a parent of the other's: a diverged history.
    let report = store.refresh_save_state(id).unwrap();
    assert_eq!(report.conflicts_detected.len(), 1);
    let again = store.refresh_save_state(id).unwrap();
    assert!(again.conflicts_detected.is_empty());
}

#[test]
fn a_received_label_renames_the_local_save_without_an_op() {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let id = store.upsert_game(&game(5)).unwrap();
    store
        .append_local_save(&entry(id, "a", 1), &hex('1'))
        .unwrap();
    let node = all_ops(&store)
        .into_iter()
        .find(|logged| logged.op.kind == "saveNode")
        .unwrap()
        .op
        .entity;
    let before = all_ops(&store).len();

    let label = op(
        "b",
        90,
        "saveLabel",
        &node,
        json!({"label": "Before the boss"}),
    );
    let (_, report) = store.receive_batch(&[label]).unwrap();

    assert_eq!(report.applied, 1);
    assert!(report.changed_games.contains(&id));
    let saved = store.save_entry(id, "a").unwrap().unwrap();
    assert_eq!(saved.label.as_deref(), Some("Before the boss"));
    assert_eq!(all_ops(&store).len(), before + 1);
}
