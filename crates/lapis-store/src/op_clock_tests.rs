use lapis_domain::OpKind;

use super::*;
use crate::op_log::append_local_in;
use crate::test_support::all_ops;
use lapis_domain::OpChange;
use serde_json::json;

fn append(store: &Store) {
    store
        .write(|tx| {
            append_local_in(tx, OpKind::Game, "g", "/title", OpChange::Set(json!("t")))?;
            Ok(())
        })
        .unwrap();
}

#[test]
fn many_ticks_are_strictly_increasing_and_persisted() {
    let store = Store::open_in_memory().unwrap();
    for _ in 0..300 {
        append(&store);
    }
    let ops = all_ops(&store);
    assert_eq!(ops.len(), 300);
    for pair in ops.windows(2) {
        assert!(pair[0].op.hlc < pair[1].op.hlc);
    }
    assert_eq!(store.clock().unwrap(), ops[299].op.hlc);
}

#[test]
fn a_failed_write_does_not_advance_the_clock() {
    let store = Store::open_in_memory().unwrap();
    append(&store);
    let before = store.clock().unwrap();
    let failed: Result<()> = store.write(|tx| {
        tick_in(tx)?;
        Err(StoreError::not_found("game", "x"))
    });
    assert!(failed.is_err());
    assert_eq!(store.clock().unwrap(), before);
}

#[test]
fn the_clock_stays_monotonic_across_restarts_and_a_backwards_wall_clock() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");
    let store = Store::open(&path).unwrap();
    append(&store);
    // The wall clock "went backwards": the stored clock is an hour ahead of now.
    let ahead = Utc::now().timestamp_millis() + 3_600_000;
    store
        .lock()
        .execute(
            "UPDATE sync_clock SET wall = ?1, counter = 0 WHERE id = 1",
            [ahead],
        )
        .unwrap();
    append(&store);
    drop(store);

    let store = Store::open(&path).unwrap();
    append(&store);
    let ops = all_ops(&store);
    let (previous, next) = (&ops[1].op.hlc, &ops[2].op.hlc);
    assert!(next > previous);
    assert_eq!(next.wall, previous.wall);
    assert_eq!(next.counter, previous.counter + 1);
    assert!(ops.windows(2).all(|p| p[0].op.hlc < p[1].op.hlc));
}

#[test]
fn a_corrupt_clock_row_is_reported() {
    let store = Store::open_in_memory().unwrap();
    store
        .lock()
        .execute("UPDATE sync_clock SET wall = -5", [])
        .unwrap();
    assert!(matches!(store.clock(), Err(StoreError::Corrupt { .. })));
    store
        .lock()
        .execute("UPDATE sync_clock SET wall = 1, counter = 1000000", [])
        .unwrap();
    assert!(matches!(store.clock(), Err(StoreError::Corrupt { .. })));
}

#[test]
fn the_op_device_is_the_configured_one_or_the_stored_device_id() {
    let store = Store::open_in_memory_as(Some("configured")).unwrap();
    assert_eq!(store.op_device_id().unwrap(), "configured");

    let store = Store::open_in_memory().unwrap();
    assert_eq!(store.op_device_id().unwrap(), store.device_id().unwrap());
}
