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
