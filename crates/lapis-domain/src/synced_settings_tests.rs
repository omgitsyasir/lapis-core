use serde_json::{Map, Value, json};

use super::*;

fn map(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

const GAME: &str = "6f1c2a3e-1b2c-4d5e-8f90-a1b2c3d4e5f6";

#[test]
fn keys_and_entities() {
    for key in ["line1", "a/b", "a~b", "~1", "ü"] {
        let field = setting_field(key).unwrap();
        assert_eq!(setting_key(&field).as_deref(), Some(key), "{key}");
    }
    assert_eq!(setting_field("a/b").as_deref(), Some("/a~1b"));
    assert_eq!(setting_field(""), None);
    for bad in ["", "/", "/a/b", "a", "/a~", "/a~2"] {
        assert_eq!(setting_key(bad), None, "{bad}");
    }

    for host in ["desktop", "tv.living-room", "a1"] {
        check_host_name(host).unwrap();
    }
    for host in ["", "Desktop", "1tv", "a b", &"a".repeat(65)] {
        assert!(check_host_name(host).is_err(), "{host}");
    }

    let entity = game_extension_settings_entity(GAME, "Example-Presence");
    assert_eq!(entity, format!("{GAME}/example-presence"));
    check_settings_entity(OpKind::GameExtensionSettings, &entity).unwrap();
    assert!(check_settings_entity(OpKind::GameExtensionSettings, "g/example").is_err());
    assert!(
        check_settings_entity(OpKind::GameExtensionSettings, &format!("{GAME}/Example")).is_err()
    );
    assert!(check_settings_entity(OpKind::GameExtensionSettings, GAME).is_err());
    assert_eq!(
        extension_config_entity("Example-Presence"),
        "example-presence"
    );
    check_settings_entity(OpKind::ExtensionConfig, "example-presence").unwrap();
    assert!(check_settings_entity(OpKind::ExtensionConfig, "Example").is_err());
    assert!(check_settings_entity(OpKind::ExtensionConfig, "a/b").is_err());
    check_settings_entity(OpKind::HostSettings, "desktop").unwrap();
    assert!(check_settings_entity(OpKind::HostSettings, "Bad Host").is_err());
    check_settings_entity(OpKind::Game, "anything").unwrap();
}

#[test]
fn diff_overlay_and_limits() {
    let old = map(json!({"a": 1, "b": 2, "c": 3}));
    let new = map(json!({"a": 1, "b": 5, "d": null}));
    assert_eq!(
        diff_settings(&old, &new),
        vec![
            ("b".into(), OpChange::Set(json!(5))),
            ("c".into(), OpChange::Tombstone),
            ("d".into(), OpChange::Set(Value::Null)),
        ]
    );
    assert!(diff_settings(&old, &old).is_empty());

    let base = map(json!({"a": [1, 2], "b": {"x": 1}, "c": 1}));
    let over = map(json!({"a": [3], "b": null}));
    assert_eq!(
        overlay_settings(base, &over),
        map(json!({"a": [3], "b": null, "c": 1}))
    );

    let many: Map<String, Value> = (0..257).map(|i| (format!("k{i}"), json!(i))).collect();
    assert_eq!(
        check_host_settings("desktop", &many),
        Err(HostSettingsProblem::TooLarge {
            paths: vec!["/".into()]
        })
    );
    let at_limit: Map<String, Value> = many.into_iter().take(256).collect();
    check_host_settings("desktop", &at_limit).unwrap();

    let big = map(json!({"big": "x".repeat(MAX_HOST_SETTING_BYTES - 1)}));
    assert!(check_host_settings("desktop", &big).is_err());
    let just = map(json!({"big": "x".repeat(MAX_HOST_SETTING_BYTES - 2)}));
    check_host_settings("desktop", &just).unwrap();
    assert_eq!(
        check_host_settings("desktop", &big),
        Err(HostSettingsProblem::TooLarge {
            paths: vec!["/big".into()]
        })
    );

    assert_eq!(
        check_host_settings("desktop", &map(json!({"": 1}))),
        Err(HostSettingsProblem::Invalid {
            paths: vec!["/".into()]
        })
    );
    assert!(matches!(
        check_host_settings("desktop", &map(json!({"a\nb": 1}))),
        Err(HostSettingsProblem::Invalid { .. })
    ));
    assert_eq!(
        check_host_settings("Bad Host", &Map::new()),
        Err(HostSettingsProblem::Invalid {
            paths: vec!["/host".into()]
        })
    );
}
