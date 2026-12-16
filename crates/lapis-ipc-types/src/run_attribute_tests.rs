//! Run attributes (IPC 1.3): the params, the result, the notification, the hello minor, the
//! `sessionInfo` member and `data.paths`.

use serde_json::json;

use crate::*;

#[test]
fn set_run_attribute_params_read_null_absent_and_a_value() {
    let null: SetRunAttributeParams =
        serde_json::from_value(json!({"key": "private", "value": null})).unwrap();
    assert_eq!(null.value, None);
    let absent: SetRunAttributeParams = serde_json::from_value(json!({"key": "private"})).unwrap();
    assert_eq!(absent, null);
    let set: SetRunAttributeParams =
        serde_json::from_value(json!({"key": "private", "value": "x"})).unwrap();
    assert_eq!(set.value.as_deref(), Some("x"));
}

#[test]
fn set_run_attribute_params_write_a_removal_as_null_byte_for_byte() {
    let text = r#"{"key":"private","value":null}"#;
    let params: SetRunAttributeParams = serde_json::from_str(text).unwrap();
    assert_eq!(serde_json::to_string(&params).unwrap(), text);
    let absent: SetRunAttributeParams = serde_json::from_str(r#"{"key":"private"}"#).unwrap();
    assert_eq!(serde_json::to_string(&absent).unwrap(), text);
}

#[test]
fn set_run_attribute_params_take_only_strings() {
    let number = json!({"key": "private", "value": 1});
    assert!(serde_json::from_value::<SetRunAttributeParams>(number).is_err());
    let mut params = SetRunAttributeParams {
        key: "Not A Key".to_owned(),
        value: Some("x".repeat(300)),
    };
    // Types only: the content rule is the engine's, answered as run.invalidAttribute.
    assert!(params.validate().is_ok());
}

#[test]
fn attribute_keys_follow_the_pattern() {
    let long_ok = format!("a{}", "b".repeat(63));
    for key in ["a", "aB.c9", "private", long_ok.as_str()] {
        assert!(is_attribute_key(key), "{key}");
    }
    let too_long = format!("a{}", "b".repeat(64));
    for key in [
        "",
        "A",
        "1a",
        "a_b",
        "a-b",
        "a/b",
        "a b",
        "é",
        "aé",
        too_long.as_str(),
    ] {
        assert!(!is_attribute_key(key), "{key}");
    }
    assert_eq!(MAX_ATTRIBUTES, 32);
    assert_eq!(MAX_ATTRIBUTE_VALUE, 256);
    assert_eq!(ATTRIBUTE_REQUESTS_PER_SECOND, 10);
}

#[test]
fn a_hello_result_without_a_minor_reads_as_minor_two_or_less() {
    let old = json!({"protocolVersion": 1, "gameId": "g"});
    let hello: HelloResult = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(hello.protocol_minor, None);
    assert_eq!(serde_json::to_value(&hello).unwrap(), old);
    let new = json!({"protocolVersion": 1, "protocolMinor": 3, "gameId": "g"});
    let hello: HelloResult = serde_json::from_value(new).unwrap();
    assert_eq!(hello.protocol_minor, Some(PROTOCOL_MINOR));
}

#[test]
fn session_info_tells_missing_attributes_from_an_empty_map() {
    let base = json!({"startedAt": "t", "playtimeSeconds": 1, "totalPlaytimeSeconds": 2});
    let old: SessionInfoResult = serde_json::from_value(base.clone()).unwrap();
    assert_eq!(old.attributes, None);
    assert_eq!(serde_json::to_value(&old).unwrap(), base);
    let mut with = base;
    with["attributes"] = json!({});
    let new: SessionInfoResult = serde_json::from_value(with.clone()).unwrap();
    assert_eq!(new.attributes, Some(Default::default()));
    assert_eq!(serde_json::to_value(&new).unwrap(), with);
}

#[test]
fn the_result_and_the_notice_carry_the_full_map() {
    let map = json!({"attributes": {"private": "true"}});
    let result: SetRunAttributeResult = serde_json::from_value(map.clone()).unwrap();
    assert_eq!(serde_json::to_value(&result).unwrap(), map);
    let notice: RunAttributesChangedNotice = serde_json::from_value(map.clone()).unwrap();
    assert_eq!(notice.attributes, result.attributes);
    assert_eq!(serde_json::to_value(&notice).unwrap(), map);
}

#[test]
fn error_data_paths_round_trip_and_are_left_out_when_empty() {
    let plain = ErrorObject::refused(RUN_INVALID_ATTRIBUTE);
    let value = serde_json::to_value(&plain).unwrap();
    assert_eq!(value["data"], json!({"code": "run.invalidAttribute"}));
    let with = ErrorObject::refused_with_paths(RUN_INVALID_ATTRIBUTE, vec!["/key".to_owned()]);
    let value = serde_json::to_value(&with).unwrap();
    assert_eq!(value["code"], REFUSED);
    assert_eq!(value["message"], "run.invalidAttribute");
    assert_eq!(value["data"]["paths"], json!(["/key"]));
    assert_eq!(serde_json::from_value::<ErrorObject>(value).unwrap(), with);
}

#[test]
fn the_new_methods_have_their_wire_names() {
    assert_eq!(Method::SetRunAttribute.as_str(), "setRunAttribute");
    assert_eq!(Method::ALL.len(), 11);
    let told = NotificationMethod::RunAttributesChanged;
    assert_eq!(told.as_str(), "runAttributesChanged");
    assert_eq!(NotificationMethod::ALL.len(), 6);
    assert_eq!(PROTOCOL_MINOR, 3);
}
