use lapis_domain::{HLC_SKEW_LIMIT_MS, Hlc};
use serde_json::{Value, json};

use super::*;
use crate::test_support::{all_ops, game};

fn remote_op(hlc: Hlc, kind: &str, extra: Value) -> Value {
    let mut op = json!({
        "opId": format!("far/{hlc}"), "schema": 1, "hlc": hlc.to_string(), "deviceId": "far",
        "kind": kind, "entity": "e", "field": "/title", "value": "T",
    });
    if let (Some(op), Some(extra)) = (op.as_object_mut(), extra.as_object()) {
        op.extend(extra.clone());
    }
    op
}

fn now_ms() -> u64 {
    u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap()
}

#[test]
fn duplicates_are_counted_and_not_stored_again() {
    let store = Store::open_in_memory().unwrap();
    let op = remote_op(Hlc::new(5, 0), "game", json!({}));

    let first = store.append_received(&[op.clone(), op.clone()]).unwrap();
    assert_eq!((first.stored.len(), first.duplicates), (1, 1));
    let again = store.append_received(&[op]).unwrap();
    assert_eq!((again.stored.len(), again.duplicates), (0, 1));

    let ops = all_ops(&store);
    assert_eq!(ops.len(), 1);
    assert!(ops[0].from_remote && !ops[0].applied);
}

#[test]
fn malformed_ops_are_rejected_with_their_index_and_not_stored() {
    let store = Store::open_in_memory().unwrap();
    let good = remote_op(Hlc::new(5, 0), "game", json!({}));
    let bad_id = remote_op(Hlc::new(6, 0), "game", json!({"opId": "nope"}));
    let mut neither = remote_op(Hlc::new(7, 0), "game", json!({}));
    neither.as_object_mut().unwrap().remove("value");
    let both = remote_op(Hlc::new(8, 0), "game", json!({"tombstone": true}));

    let report = store
        .append_received(&[good, bad_id, json!("text"), both, neither])
        .unwrap();
    assert_eq!(report.stored.len(), 1);
    let indexes: Vec<usize> = report.rejected.iter().map(|(i, _)| *i).collect();
    assert_eq!(indexes, [1, 2, 3, 4]);
    assert_eq!(all_ops(&store).len(), 1);
}

#[test]
fn newer_schema_and_unknown_kinds_are_stored_unapplied_with_their_fields() {
    let store = Store::open_in_memory().unwrap();
    let op = remote_op(
        Hlc::new(5, 0),
        "hologram",
        json!({"schema": 9, "future": {"a": 1}}),
    );

    store.append_received(&[op]).unwrap();
    let logged = &all_ops(&store)[0];
    assert!(!logged.applied && logged.from_remote);
    assert_eq!((logged.op.schema, logged.op.kind.as_str()), (9, "hologram"));
    assert_eq!(logged.op.extra["future"], json!({"a": 1}));
}

#[test]
fn a_remote_clock_ahead_advances_the_local_one() {
    let store = Store::open_in_memory().unwrap();
    let ahead = Hlc::new(now_ms() + 60_000, 7);
    let report = store
        .append_received(&[remote_op(ahead, "game", json!({}))])
        .unwrap();
    assert!(!report.skewed);
    assert!(store.clock().unwrap() > ahead);

    store.upsert_game(&game(70)).unwrap();
    let local = all_ops(&store)
        .into_iter()
        .find(|l| !l.from_remote)
        .unwrap();
    assert!(local.op.hlc > ahead);
}

#[test]
fn a_remote_clock_over_five_minutes_ahead_is_flagged_and_capped() {
    let store = Store::open_in_memory().unwrap();
    let before = now_ms();
    let far = Hlc::new(before + HLC_SKEW_LIMIT_MS * 10, 3);
    let report = store
        .append_received(&[remote_op(far, "game", json!({}))])
        .unwrap();
    assert!(report.skewed);

    let clock = store.clock().unwrap();
    assert!(clock.wall <= now_ms() + HLC_SKEW_LIMIT_MS);
    assert!(clock.wall >= before + HLC_SKEW_LIMIT_MS);
    // Stored as written.
    assert_eq!(all_ops(&store)[0].op.hlc, far);
}

#[test]
fn nothing_is_applied_to_the_game_tables() {
    let store = Store::open_in_memory().unwrap();
    let mut op = remote_op(Hlc::new(5, 0), "game", json!({"field": ""}));
    op["entity"] = json!(uuid::Uuid::new_v4().to_string());
    store.append_received(&[op]).unwrap();
    assert!(store.games().unwrap().is_empty());
}
