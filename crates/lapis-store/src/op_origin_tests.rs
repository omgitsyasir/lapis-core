use lapis_domain::{Hlc, OpChange};
use serde_json::json;
use uuid::Uuid;

use crate::Store;
use crate::test_support::{all_ops, remote_op};

fn created(id: Uuid) -> serde_json::Value {
    remote_op(
        "a",
        Hlc::new(10, 0),
        "game",
        &id.to_string(),
        "",
        OpChange::Set(json!({})),
    )
}

fn origin(store: &Store, seq: i64) -> Option<String> {
    store
        .lock()
        .query_row(
            "SELECT remote_id FROM sync_ops WHERE seq = ?1",
            [seq],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn the_instance_is_recorded_for_new_ops_only() {
    let store = Store::open_in_memory().unwrap();
    let id = Uuid::new_v4();
    let (received, report) = store.receive_from(Some("one"), &[created(id)]).unwrap();
    assert_eq!(received.stored.len(), 1);
    assert_eq!(report.applied, 1);
    assert_eq!(origin(&store, received.stored[0]).as_deref(), Some("one"));

    // The same op through another instance is a duplicate and keeps its first origin.
    let (again, _) = store.receive_from(Some("two"), &[created(id)]).unwrap();
    assert_eq!((again.stored.len(), again.duplicates), (0, 1));
    assert_eq!(origin(&store, received.stored[0]).as_deref(), Some("one"));
}

#[test]
fn no_instance_leaves_the_origin_empty_and_matches_receive_batch() {
    let (a, b) = (
        Store::open_in_memory().unwrap(),
        Store::open_in_memory().unwrap(),
    );
    let op = created(Uuid::new_v4());
    let (ra, ma) = a.receive_from(None, std::slice::from_ref(&op)).unwrap();
    let (rb, mb) = b.receive_batch(&[op]).unwrap();
    assert_eq!((ra, ma), (rb, mb));
    assert_eq!(origin(&a, all_ops(&a)[0].seq), None);
}
