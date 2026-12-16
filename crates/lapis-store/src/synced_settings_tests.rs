use std::collections::BTreeMap;

use lapis_domain::OpKind;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::test_support::{all_ops, game};
use crate::{Store, StoreError};

fn map(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn kinds_after(store: &Store, seq: i64) -> Vec<(String, String)> {
    store
        .ops_since(seq, 2000)
        .unwrap()
        .into_iter()
        .map(|l| (l.op.kind, l.op.field))
        .collect()
}

fn stored_game(store: &Store) -> Uuid {
    store.upsert_game(&game(1)).unwrap()
}

#[test]
fn game_settings_write_only_changes() {
    let store = Store::open_in_memory().unwrap();
    let id = stored_game(&store);
    assert_eq!(
        store.game_extension_settings(id, "Ext").unwrap(),
        map(json!({}))
    );

    let first = store
        .set_game_extension_settings(id, "Ext", &map(json!({"a": 1, "b/c": {"x": [1]}})))
        .unwrap();
    assert!(first.changed);
    assert_eq!(first.values, map(json!({"a": 1, "b/c": {"x": [1]}})));

    let seq = store.newest_op_seq().unwrap();
    let same = store
        .set_game_extension_settings(id, "ext", &map(json!({"a": 1, "b/c": {"x": [1]}})))
        .unwrap();
    assert!(!same.changed);
    assert_eq!(store.newest_op_seq().unwrap(), seq);

    let next = store
        .set_game_extension_settings(id, "ext", &map(json!({"a": 2, "d": null})))
        .unwrap();
    assert_eq!(next.values, map(json!({"a": 2, "d": null})));
    let ops = kinds_after(&store, seq);
    let kind = "gameExtensionSettings".to_owned();
    assert_eq!(
        ops,
        vec![
            (kind.clone(), "/a".into()),
            (kind.clone(), "/b~1c".into()),
            (kind, "/d".into())
        ]
    );
    let entity = format!("{id}/ext");
    assert!(all_ops(&store).iter().any(|l| l.op.entity == entity));

    let cleared = store
        .set_game_extension_settings(id, "ext", &Map::new())
        .unwrap();
    assert!(cleared.changed);
    assert!(cleared.values.is_empty());
    assert!(store.game_extension_settings(id, "ext").unwrap().is_empty());
}

#[test]
fn game_settings_need_a_stored_game() {
    let store = Store::open_in_memory().unwrap();
    let missing = Uuid::from_u128(9);
    assert!(matches!(
        store.game_extension_settings(missing, "ext"),
        Err(StoreError::NotFound { entity: "game", .. })
    ));
    assert!(matches!(
        store.set_game_extension_settings(missing, "ext", &Map::new()),
        Err(StoreError::NotFound { entity: "game", .. })
    ));
}

#[test]
fn host_settings_null_is_a_value() {
    let store = Store::open_in_memory().unwrap();
    assert!(store.host_settings("desktop").unwrap().is_empty());
    let set: BTreeMap<String, Option<Value>> = [
        ("theme".to_owned(), Some(json!("dark"))),
        ("nothing".to_owned(), Some(Value::Null)),
    ]
    .into();
    let written = store.set_host_settings("desktop", &set).unwrap();
    assert!(written.changed);
    assert_eq!(
        written.values,
        map(json!({"theme": "dark", "nothing": null}))
    );

    let seq = store.newest_op_seq().unwrap();
    assert!(!store.set_host_settings("desktop", &set).unwrap().changed);
    assert_eq!(store.newest_op_seq().unwrap(), seq);

    let remove: BTreeMap<String, Option<Value>> = [("theme".to_owned(), None)].into();
    let removed = store.set_host_settings("desktop", &remove).unwrap();
    assert_eq!(removed.values, map(json!({"nothing": null})));
    assert!(store.host_settings("other").unwrap().is_empty());
    assert!(store.host_settings("Bad Host").is_err());
}

#[test]
fn fixture_ops_apply() {
    let text = include_str!("../../../protocol/v1/fixtures/sidecar/pullOps/settings-ops.json");
    let fixture: Value = serde_json::from_str(text).unwrap();
    let ops = fixture["exchange"][1]["expect"]["result"]["ops"]
        .as_array()
        .cloned()
        .unwrap();
    assert_eq!(ops.len(), 5);

    let store = Store::open_in_memory().unwrap();
    let game_id: Uuid = "0b0f4c6e-5a43-4d7e-9a43-2f4f3c1d7a10".parse().unwrap();
    let (_, report) = store.receive_from(Some("r"), &ops).unwrap();
    assert!(report.invalid.is_empty(), "{:?}", report.invalid);
    assert_eq!(report.applied, 5);
    assert_eq!(
        report
            .game_settings_changed
            .iter()
            .cloned()
            .collect::<Vec<_>>(),
        vec![(game_id, "example-presence".to_owned())]
    );
    assert!(report.host_settings_changed.contains("desktop"));
    assert!(
        report
            .extension_configs_changed
            .contains("example-presence")
    );

    assert_eq!(
        store.host_settings("desktop").unwrap(),
        map(json!({"theme": "dark"}))
    );
    assert_eq!(
        store.extension_config("example-presence").unwrap(),
        Some(json!({"browsing": "chrome"}))
    );
    // The game isn't stored, so only the raw view shows its map.
    let view = store
        .read(|tx| {
            crate::synced_settings::settings_view_in(
                tx,
                OpKind::GameExtensionSettings,
                &format!("{game_id}/example-presence"),
            )
        })
        .unwrap();
    assert_eq!(
        view,
        map(json!({"line1": {"template": "Playing {title}", "enabled": true}, "futureKey": null}))
    );
}
