use lapis_domain::{HeadsOutcome, SaveLineageEntry};
use uuid::Uuid;

use crate::test_support::{all_ops, at, game, head_op, hex, node_op};
use crate::{Store, StoreError};

fn entry(game_id: Uuid, save_id: &str, second: u32) -> SaveLineageEntry {
    SaveLineageEntry {
        game_id,
        provider: "local".into(),
        save_id: save_id.into(),
        device_id: Some("pc".into()),
        saved_at: at(second),
        recorded_at: at(second),
        size_bytes: Some(7),
        ..Default::default()
    }
}

fn kinds(store: &Store) -> Vec<String> {
    all_ops(store).into_iter().map(|l| l.op.kind).collect()
}

#[test]
fn an_adopted_node_keeps_its_id_and_moves_the_head_without_a_new_node() {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let id = store.upsert_game(&game(5)).unwrap();
    store
        .append_local_save(&entry(id, "a", 1), &hex('1'))
        .unwrap();
    let own = store.save_nodes(id).unwrap().remove(0).node;
    let (theirs, theirs_op) = node_op("b", 50, id, '9', &[&own]);
    store
        .receive_batch(&[theirs_op, head_op("b", 51, id, &theirs)])
        .unwrap();
    let nodes_before = kinds(&store).iter().filter(|k| *k == "saveNode").count();

    let report = store
        .append_adopted_save(&entry(id, "saves:imported", 55), &hex('9'), &theirs)
        .unwrap();

    assert!(report.conflicts_detected.is_empty());
    let nodes_after = kinds(&store).iter().filter(|k| *k == "saveNode").count();
    assert_eq!(nodes_after, nodes_before);
    assert_eq!(
        store.save_merge_state(id).unwrap(),
        HeadsOutcome::Single {
            node: theirs.clone()
        }
    );
    let rows = store.save_nodes(id).unwrap();
    assert!(
        rows.iter()
            .find(|n| n.node == theirs)
            .unwrap()
            .head_of
            .contains(&"pc".to_owned())
    );
    // Adopting the same state again still records a row.
    store
        .append_adopted_save(&entry(id, "saves:imported", 56), &hex('9'), &theirs)
        .unwrap();
}

#[test]
fn adopting_an_unknown_node_or_the_wrong_manifest_fails() {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let id = store.upsert_game(&game(5)).unwrap();
    let (theirs, theirs_op) = node_op("b", 50, id, '9', &[]);
    store.receive_batch(&[theirs_op]).unwrap();

    let missing = store.append_adopted_save(&entry(id, "x", 1), &hex('9'), &hex('e'));
    assert!(matches!(missing, Err(StoreError::NotFound { .. })));
    let wrong = store.append_adopted_save(&entry(id, "x", 1), &hex('8'), &theirs);
    assert!(matches!(wrong, Err(StoreError::NotFound { .. })));
    assert!(store.save_history(id, 10).unwrap().is_empty());
}

#[test]
fn a_merge_node_with_both_heads_clears_the_conflict_and_parents_the_next_save() {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let id = store.upsert_game(&game(5)).unwrap();
    store
        .append_local_save(&entry(id, "a", 1), &hex('1'))
        .unwrap();
    let own = store.save_nodes(id).unwrap().remove(0).node;
    let (theirs, theirs_op) = node_op("b", 50, id, '9', &[]);
    store
        .receive_batch(&[theirs_op, head_op("b", 51, id, &theirs)])
        .unwrap();
    assert_eq!(store.save_conflicts(Some(id)).unwrap().len(), 1);

    let parents = vec![own.clone(), theirs.clone()];
    let labels = vec![(theirs.clone(), "from b".to_owned())];
    let (merge, report) = store
        .append_merge_save(&entry(id, "saves:merge", 57), &hex('5'), &parents, &labels)
        .unwrap();

    assert_eq!(report.conflicts_cleared.len(), 1);
    assert!(store.save_conflicts(Some(id)).unwrap().is_empty());
    let row = store.save_node(id, &merge).unwrap().unwrap();
    assert_eq!(row.parents.len(), 2);
    assert!(row.head_of.contains(&"pc".to_owned()));
    let other = store.save_node(id, &theirs).unwrap().unwrap();
    assert_eq!(other.label.as_deref(), Some("from b"));

    let mut following = entry(id, "saves:next", 58);
    following.parent_save_id = Some("saves:merge".into());
    store.append_local_save(&following, &hex('6')).unwrap();
    let next = store.save_nodes(id).unwrap().remove(0);
    assert_eq!(next.parents, [merge]);
}
