use chrono::{TimeZone, Utc};
use lapis_domain::{Hlc, OpChange};
use serde_json::json;

use crate::test_support::remote_op;
use crate::{Store, StoreError};

fn record(device: &str, wall: u64, name: &str) -> serde_json::Value {
    remote_op(
        device,
        Hlc::new(wall, 0),
        "device",
        device,
        "",
        OpChange::Set(json!({"name": name, "os": "linux"})),
    )
}

fn now() -> u64 {
    u64::try_from(Utc::now().timestamp_millis()).unwrap()
}

#[test]
fn own_record_keeps_what_a_partial_write_leaves_alone() {
    let store = Store::open_in_memory().unwrap();
    assert!(
        store
            .write_own_device(Some("Desk"), "windows", None)
            .unwrap()
    );
    let when = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
    assert!(store.write_own_device(None, "windows", Some(when)).unwrap());
    // Unchanged writes append nothing.
    let before = store.newest_op_seq().unwrap();
    assert!(!store.write_own_device(None, "windows", None).unwrap());
    assert!(
        !store
            .write_own_device(Some("Desk"), "windows", Some(when))
            .unwrap()
    );
    assert_eq!(store.newest_op_seq().unwrap(), before);

    let me = &store.devices().unwrap()[0];
    let value = me.value.as_ref().unwrap();
    assert_eq!(
        (value.name.as_str(), value.os.as_str(), value.last_sync_at),
        ("Desk", "windows", Some(when))
    );
}

#[test]
fn a_first_record_without_a_name_gets_a_default_and_a_blank_name_fails() {
    let store = Store::open_in_memory_as(Some("abcdef123456")).unwrap();
    store.write_own_device(None, "linux", None).unwrap();
    assert_eq!(
        store.devices().unwrap()[0].value.as_ref().unwrap().name,
        "Device abcdef12"
    );
    assert!(store.write_own_device(Some("   "), "linux", None).is_err());
}

#[test]
fn received_devices_list_with_via_and_last_seen_and_this_one_first() {
    let store = Store::open_in_memory().unwrap();
    store.write_own_device(Some("Zed"), "linux", None).unwrap();
    store
        .receive_from(Some("hub"), &[record("far", 5_000, "Alpha")])
        .unwrap();

    let devices = store.devices().unwrap();

    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].device_id, store.op_device_id().unwrap());
    let far = &devices[1];
    assert_eq!(far.value.as_ref().unwrap().name, "Alpha");
    assert_eq!(far.via, ["hub"]);
    assert_eq!(far.last_seen.unwrap().timestamp_millis(), 5_000);
    assert!(devices[0].via.is_empty());
}

#[test]
fn forgetting_hides_until_the_device_writes_its_record_again() {
    let store = Store::open_in_memory().unwrap();
    store
        .receive_from(Some("hub"), &[record("far", 5_000, "Alpha")])
        .unwrap();

    assert!(store.forget_device("far").unwrap());
    assert!(!store.forget_device("far").unwrap());
    let hidden = store
        .devices()
        .unwrap()
        .into_iter()
        .find(|d| d.device_id == "far")
        .unwrap();
    assert!(hidden.value.is_none());

    // Its other ops don't bring it back; a new record does.
    let ops = [remote_op(
        "far",
        Hlc::new(now() + 10_000, 0),
        "game",
        "e",
        "",
        OpChange::Set(json!({})),
    )];
    store.receive_from(Some("hub"), &ops).unwrap();
    assert!(
        store
            .devices()
            .unwrap()
            .iter()
            .find(|d| d.device_id == "far")
            .unwrap()
            .value
            .is_none()
    );
    store
        .receive_from(Some("hub"), &[record("far", now() + 20_000, "Alpha 2")])
        .unwrap();
    let back = store
        .devices()
        .unwrap()
        .into_iter()
        .find(|d| d.device_id == "far")
        .unwrap();
    assert_eq!(back.value.unwrap().name, "Alpha 2");
}

#[test]
fn forgetting_this_device_or_a_stranger() {
    let store = Store::open_in_memory().unwrap();
    let own = store.op_device_id().unwrap();
    assert!(matches!(
        store.forget_device(&own),
        Err(StoreError::ThisDevice)
    ));
    assert!(!store.forget_device("never-seen").unwrap());
}
