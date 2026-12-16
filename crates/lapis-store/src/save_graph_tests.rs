use lapis_domain::SaveLineageEntry;
use uuid::Uuid;

use crate::Store;
use crate::test_support::{at, game, head_op, hex, node_op, record_ops};

fn entry(game_id: Uuid, save_id: &str, second: u32) -> SaveLineageEntry {
    SaveLineageEntry {
        game_id,
        provider: "local".into(),
        save_id: save_id.into(),
        device_id: Some("pc".into()),
        saved_at: at(second),
        recorded_at: at(second),
        size_bytes: Some(10),
        ..Default::default()
    }
}

#[test]
fn nodes_of_two_devices_list_newest_first_with_heads_and_labels() {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let id = Uuid::new_v4();
    store.receive_batch(&record_ops(id)).unwrap();
    let (root, root_op) = node_op("a", 10, id, '0', &[]);
    let (tip, tip_op) = node_op("a", 40, id, '1', &[&root]);
    store
        .receive_batch(&[root_op, tip_op, head_op("a", 41, id, &tip)])
        .unwrap();

    let nodes = store.save_nodes(id).unwrap();

    let order: Vec<&str> = nodes.iter().map(|n| n.node.as_str()).collect();
    assert_eq!(order, [tip.as_str(), root.as_str()]);
    assert_eq!(nodes[0].head_of, ["a"]);
    assert!(nodes[1].head_of.is_empty());
    assert_eq!(
        (nodes[0].parents.clone(), nodes[0].manifest.clone()),
        (vec![root.clone()], hex('1'))
    );
    assert_eq!(nodes[0].size_bytes, 1);
    assert!(!nodes[0].conflict);
    assert_eq!(store.save_node(id, &root).unwrap().unwrap().node, root);
    assert!(store.save_node(id, &hex('f')).unwrap().is_none());
    assert!(store.save_nodes(Uuid::new_v4()).unwrap().is_empty());
}

#[test]
fn a_label_comes_from_the_local_row_when_no_label_op_says_otherwise() {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let id = store.upsert_game(&game(5)).unwrap();
    store
        .append_local_save(&entry(id, "a", 1), &hex('1'))
        .unwrap();
    store.set_save_label(id, "a", Some("Before boss")).unwrap();
    let node = store.save_nodes(id).unwrap().remove(0);
    assert_eq!(node.label.as_deref(), Some("Before boss"));
    assert_eq!(node.head_of, ["pc"]);
}

#[test]
fn a_node_merged_over_a_different_state_is_a_conflict_copy() {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let id = Uuid::new_v4();
    store.receive_batch(&record_ops(id)).unwrap();
    let (root, root_op) = node_op("a", 10, id, '0', &[]);
    let (left, left_op) = node_op("a", 11, id, '1', &[&root]);
    let (right, right_op) = node_op("b", 11, id, '2', &[&root]);
    let (merged, merged_op) = node_op("a", 20, id, '3', &[&left, &right]);
    store
        .receive_batch(&[root_op, left_op, right_op, merged_op])
        .unwrap();

    let nodes = store.save_nodes(id).unwrap();
    let flag = |n: &str| nodes.iter().find(|x| x.node == n).unwrap().conflict;

    assert!(flag(&left) && flag(&right));
    assert!(!flag(&root) && !flag(&merged));
}

#[test]
fn equal_times_list_a_child_before_its_parents_and_then_the_greater_id_first() {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let id = Uuid::new_v4();
    store.receive_batch(&record_ops(id)).unwrap();
    // One `savedAt` for every node: walls 60 s apart show the same second.
    let (root, root_op) = node_op("a", 10, id, '0', &[]);
    let (child, child_op) = node_op("a", 70, id, '1', &[&root]);
    let (grand, grand_op) = node_op("a", 130, id, '2', &[&child]);
    // Two siblings of the same depth as `child`, so only the id tells them apart.
    let (low, low_op) = node_op("b", 10, id, '3', &[&root]);
    let (high, high_op) = node_op("b", 70, id, '4', &[&root]);
    store
        .receive_batch(&[root_op, child_op, grand_op, low_op, high_op])
        .unwrap();

    let order: Vec<String> = store
        .save_nodes(id)
        .unwrap()
        .into_iter()
        .map(|n| n.node)
        .collect();

    let at = |node: &String| order.iter().position(|n| n == node).unwrap();
    assert_eq!(order.len(), 5);
    assert_eq!(at(&root), 4, "the root is last: {order:?}");
    assert!(at(&grand) < at(&child), "a child sorts before its parent");
    assert_eq!(at(&grand), 0, "the deepest comes first");
    let (first, second) = if high > low {
        (&high, &low)
    } else {
        (&low, &high)
    };
    assert!(
        at(first) < at(second),
        "the greater id comes first on a tie"
    );
    // Siblings of `child` share its depth, so the ids order all three of them.
    let mut level = [child.clone(), low.clone(), high.clone()];
    level.sort_by(|a, b| b.cmp(a));
    let seen: Vec<&String> = order.iter().filter(|n| level.contains(n)).collect();
    assert_eq!(seen, level.iter().collect::<Vec<_>>());
}
