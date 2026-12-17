use lapis_domain::{OpChange, OpKind};
use serde_json::json;

use crate::Store;

fn ops(store: &Store) -> i64 {
    store
        .lock()
        .query_row("SELECT count(*) FROM sync_ops", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn next_version_is_strictly_greater_on_every_call_and_writes_no_op() {
    let store = Store::open_in_memory().unwrap();
    let mut last = store.next_version().unwrap();
    for _ in 0..50 {
        let next = store.next_version().unwrap();
        assert!(next > last);
        last = next;
    }
    assert_eq!(ops(&store), 0);
    // The clock moved, so the next op is later too.
    assert_eq!(store.clock().unwrap(), last);
    let op = store
        .write_identity_op(OpKind::UserKey, "u", OpChange::Set(json!({"a": 1})))
        .unwrap();
    assert!(op.hlc > last);
    assert!(store.next_version().unwrap() > op.hlc);
}

#[test]
fn versions_go_up_across_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    let before = {
        let store = Store::open(&path).unwrap();
        store.next_version().unwrap();
        store.next_version().unwrap()
    };
    let store = Store::open(&path).unwrap();
    let after = store.next_version().unwrap();
    assert!(after > before);
    assert_eq!(ops(&store), 0);
    // The text of a version is the 23 characters a document carries.
    assert_eq!(after.to_string().len(), 23);
}
