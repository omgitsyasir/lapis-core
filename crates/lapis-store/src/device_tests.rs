use super::*;

#[test]
fn the_device_id_is_generated_once_and_kept_across_reopens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records.db");

    let first = Store::open(&path).unwrap().device_id().unwrap();
    let parsed = Uuid::parse_str(&first).unwrap();
    assert_eq!(first, parsed.hyphenated().to_string());
    assert_eq!(parsed.get_version_num(), 4);

    let store = Store::open(&path).unwrap();
    assert_eq!(store.device_id().unwrap(), first);
    assert_eq!(store.device_id().unwrap(), first);
}

#[test]
fn an_existing_device_id_is_returned_unchanged() {
    let store = Store::open_in_memory().unwrap();
    store
        .set_setting(&device_id_key(), &"living-room".to_owned())
        .unwrap();

    assert_eq!(store.device_id().unwrap(), "living-room");
}
