use serde_json::json;

use crate::Store;

#[test]
fn a_config_round_trips_by_id_in_any_case_and_is_overwritten() {
    let store = Store::open_in_memory_as(Some("op-device")).unwrap();
    assert_eq!(store.extension_config("ext").unwrap(), None);

    store
        .set_extension_config("Ext", &json!({"port": 1}))
        .unwrap();
    assert_eq!(
        store.extension_config("EXT").unwrap(),
        Some(json!({"port": 1}))
    );

    store
        .set_extension_config("ext", &json!({"port": 2}))
        .unwrap();
    assert_eq!(
        store.extension_config("Ext").unwrap(),
        Some(json!({"port": 2}))
    );
    assert_eq!(store.extension_config("other").unwrap(), None);
    // Not a setting.
    assert!(store.all_setting_keys().unwrap().is_empty());
}

#[test]
fn config_writes_ops_for_changes() {
    let store = Store::open_in_memory_as(Some("op-device")).unwrap();
    let ops_of = |store: &Store| -> Vec<(String, String, String)> {
        store
            .ops_since(0, 2000)
            .unwrap()
            .into_iter()
            .filter(|l| l.op.kind == "extensionConfig")
            .map(|l| (l.op.entity, l.op.field, format!("{:?}", l.op.value)))
            .collect()
    };
    assert!(
        store
            .set_extension_config("Ext", &json!({"a": 1, "b/c": 2}))
            .unwrap()
    );
    let first = ops_of(&store);
    assert_eq!(first.len(), 2);
    assert!(first.iter().all(|(entity, _, _)| entity == "ext"));
    assert!(first.iter().any(|(_, field, _)| field == "/b~1c"));

    assert!(
        !store
            .set_extension_config("ext", &json!({"a": 1, "b/c": 2}))
            .unwrap()
    );
    assert_eq!(ops_of(&store).len(), 2);

    assert!(store.set_extension_config("EXT", &json!({"a": 5})).unwrap());
    let after = ops_of(&store);
    // One Set for a, one Tombstone for b/c.
    assert_eq!(after.len(), 4);
    assert_eq!(
        store.extension_config("ext").unwrap(),
        Some(json!({"a": 5}))
    );
}
