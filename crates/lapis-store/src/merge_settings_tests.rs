use lapis_domain::{Hlc, OpChange};
use serde_json::{Map, Value, json};

use crate::Store;
use crate::test_support::{game, remote_op};

fn map(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn host_op(device: &str, wall: u64, field: &str, change: OpChange) -> Value {
    remote_op(
        device,
        Hlc::new(wall, 0),
        "hostSettings",
        "desktop",
        field,
        change,
    )
}

fn set(value: Value) -> OpChange {
    OpChange::Set(value)
}

#[test]
fn lww_per_key_any_order() {
    let ops = [
        host_op("a", 5, "/theme", set(json!("light"))),
        host_op("b", 7, "/theme", set(json!("dark"))),
        host_op("a", 6, "/size", set(json!(2))),
        host_op("b", 9, "/size", OpChange::Tombstone),
    ];
    let forward = Store::open_in_memory().unwrap();
    forward.receive_from(None, &ops).unwrap();
    let backward = Store::open_in_memory().unwrap();
    for op in ops.iter().rev() {
        backward
            .receive_from(None, std::slice::from_ref(op))
            .unwrap();
    }
    for store in [&forward, &backward] {
        assert_eq!(
            store.host_settings("desktop").unwrap(),
            map(json!({"theme": "dark"}))
        );
    }

    // The same wall time falls back to the device id.
    let tie = Store::open_in_memory().unwrap();
    let (_, report) = tie
        .receive_from(
            None,
            &[
                host_op("b", 5, "/k", set(json!("b"))),
                host_op("a", 5, "/k", set(json!("a"))),
            ],
        )
        .unwrap();
    assert_eq!(
        tie.host_settings("desktop").unwrap(),
        map(json!({"k": "b"}))
    );
    assert_eq!(report.host_settings_changed.len(), 1);
}

#[test]
fn unknown_keys_pass_through() {
    let store = Store::open_in_memory().unwrap();
    let id = store.upsert_game(&game(1)).unwrap();
    let entity = format!("{id}/example-presence");
    let ops = [
        remote_op(
            "a",
            Hlc::new(5, 0),
            "gameExtensionSettings",
            &entity,
            "/mystery",
            set(json!({"x": [1, null]})),
        ),
        remote_op(
            "a",
            Hlc::new(6, 0),
            "gameExtensionSettings",
            &entity,
            "/nothing",
            set(Value::Null),
        ),
    ];
    let (_, report) = store.receive_from(None, &ops).unwrap();
    assert!(report.invalid.is_empty());
    assert!(
        report
            .game_settings_changed
            .contains(&(id, "example-presence".to_owned()))
    );
    assert_eq!(
        store
            .game_extension_settings(id, "Example-Presence")
            .unwrap(),
        map(json!({"mystery": {"x": [1, null]}, "nothing": null}))
    );
    // A local write keeps them: they are re-sent unchanged and write no op.
    let seq = store.newest_op_seq().unwrap();
    let kept = store
        .set_game_extension_settings(
            id,
            "example-presence",
            &map(json!({"mystery": {"x": [1, null]}, "nothing": null})),
        )
        .unwrap();
    assert!(!kept.changed);
    assert_eq!(store.newest_op_seq().unwrap(), seq);
}

#[test]
fn older_op_reports_nothing() {
    let store = Store::open_in_memory().unwrap();
    let newer = host_op("a", 9, "/theme", set(json!("dark")));
    let (_, first) = store.receive_from(None, &[newer]).unwrap();
    assert!(first.host_settings_changed.contains("desktop"));
    let (_, second) = store
        .receive_from(None, &[host_op("b", 3, "/theme", set(json!("old")))])
        .unwrap();
    assert_eq!(second.applied, 1);
    assert!(second.host_settings_changed.is_empty());
    assert_eq!(
        store.host_settings("desktop").unwrap(),
        map(json!({"theme": "dark"}))
    );
}

#[test]
fn extension_config_materialized() {
    let store = Store::open_in_memory().unwrap();
    let op = |wall, field: &str, change| {
        remote_op(
            "a",
            Hlc::new(wall, 0),
            "extensionConfig",
            "example-presence",
            field,
            change,
        )
    };
    assert_eq!(store.extension_config("Example-Presence").unwrap(), None);
    let (_, report) = store
        .receive_from(
            None,
            &[
                op(5, "/browsing", set(json!("chrome"))),
                op(6, "/port", set(json!(1))),
            ],
        )
        .unwrap();
    assert!(
        report
            .extension_configs_changed
            .contains("example-presence")
    );
    assert_eq!(
        store.extension_config("EXAMPLE-presence").unwrap(),
        Some(json!({"browsing": "chrome", "port": 1}))
    );

    let (_, again) = store
        .receive_from(None, &[op(7, "/port", set(json!(1)))])
        .unwrap();
    assert!(again.extension_configs_changed.is_empty());

    let (_, removed) = store
        .receive_from(None, &[op(8, "/port", OpChange::Tombstone)])
        .unwrap();
    assert!(
        removed
            .extension_configs_changed
            .contains("example-presence")
    );
    assert_eq!(
        store.extension_config("example-presence").unwrap(),
        Some(json!({"browsing": "chrome"}))
    );

    // An existing row under another spelling is the one updated.
    let kept = Store::open_in_memory().unwrap();
    kept.set_extension_config("Example-Presence", &json!({"a": 1}))
        .unwrap();
    kept.receive_from(None, &[op(5, "/b", set(json!(2)))])
        .unwrap();
    assert_eq!(
        kept.extension_config("example-presence").unwrap(),
        Some(json!({"a": 1, "b": 2}))
    );
    let count: i64 = kept
        .lock()
        .query_row("SELECT count(*) FROM extension_configs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
}
