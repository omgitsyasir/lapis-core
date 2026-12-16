use super::*;
use serde_json::json;

#[test]
fn unknown_members_round_trip() {
    let text = json!({"name": "Desk", "os": "linux", "gpu": {"a": 1}});
    let value: DeviceValue = serde_json::from_value(text.clone()).unwrap();
    assert_eq!(value.extra["gpu"], json!({"a": 1}));
    assert_eq!(serde_json::to_value(&value).unwrap(), text);
}

#[test]
fn name_and_os_are_checked() {
    let ok = DeviceValue {
        name: " Desk ".into(),
        os: "linux".into(),
        last_sync_at: None,
        extra: BTreeMap::new(),
    };
    assert!(ok.check().is_ok());
    let blank = DeviceValue {
        name: "  ".into(),
        ..ok.clone()
    };
    assert!(blank.check().is_err());
    let long = DeviceValue {
        name: "x".repeat(129),
        ..ok.clone()
    };
    assert!(long.check().is_err());
    let no_os = DeviceValue {
        os: String::new(),
        ..ok
    };
    assert!(no_os.check().is_err());
}
