use lapis_domain::{ExtensionKind, ExtensionManifest};
use serde_json::{Map, Value, json};

use crate::ExtensionError;
use crate::test_support::{Fixture, install, manifest};

const FILES: &[(&str, &[u8])] = &[("bin/tool.exe", b"program")];

fn config_schema() -> Value {
    json!({"type": "object", "properties": {
        "browsing": {"type": "string", "default": "off"},
        "token": {"type": "string", "format": "secret"}
    }})
}

fn settings_schema() -> Value {
    json!({"type": "object", "properties": {
        "line1": {"type": "object", "properties": {"template": {"type": "string"}}},
        "applicationId": {"type": "string"}
    }})
}

fn presence(config: bool, settings: bool) -> ExtensionManifest {
    let mut presence = manifest("Example-Presence", ExtensionKind::Acquisition, FILES);
    presence.provides = vec!["acquisition:presence".into()];
    presence.entry_points = vec!["bin/tool.exe".into()];
    presence.config_schema = config.then(config_schema);
    presence.game_settings_schema = settings.then(settings_schema);
    presence
}

fn fixture(config: bool, settings: bool) -> Fixture {
    let fixture = Fixture::new();
    install(&fixture.root, &presence(config, settings), FILES);
    fixture.reload();
    fixture
}

fn map(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

#[test]
fn check_game_settings_errors() {
    let f = fixture(false, true);
    let none = Map::new();
    let good = map(json!({"line1": {"template": "Playing"}, "other": 1}));

    let missing = f.manager.check_game_settings("nope", &none, &none);
    assert!(matches!(missing, Err(ExtensionError::NotFound(_))));
    // "other" is not a property.
    let refused = f
        .manager
        .check_game_settings("example-presence", &none, &good)
        .unwrap_err();
    let ExtensionError::InvalidGameSettings { paths, .. } = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(paths, &["/other".to_owned()]);

    let bad = map(json!({"line1": {"template": 5}}));
    let refused = f
        .manager
        .check_game_settings("example-presence", &none, &bad)
        .unwrap_err();
    let ExtensionError::InvalidGameSettings { id, paths, .. } = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(id, "Example-Presence");
    assert_eq!(paths, &["/line1/template".to_owned()]);

    // Re-sending the stored value is not checked.
    let id = f
        .manager
        .check_game_settings("EXAMPLE-PRESENCE", &bad, &bad)
        .unwrap();
    assert_eq!(id, "Example-Presence");

    let plain = fixture(true, false);
    let refused = plain
        .manager
        .check_game_settings("example-presence", &none, &none);
    assert!(matches!(refused, Err(ExtensionError::NoGameSettings(id)) if id == "Example-Presence"));
    assert!(matches!(
        plain.manager.game_settings_schema("example-presence"),
        Err(ExtensionError::NoGameSettings(_))
    ));
}

#[test]
fn plain_config_without_keychain() {
    let f = fixture(true, true);
    f.secrets.set_unavailable(true);
    let (id, config) = f.manager.plain_config("EXAMPLE-presence").unwrap();
    assert_eq!(id, "Example-Presence");
    assert_eq!(config, map(json!({"browsing": "off"})));

    f.manager
        .store
        .set_extension_config(&id, &json!({"browsing": "on", "extra": [1]}))
        .unwrap();
    let (_, config) = f.manager.plain_config(&id).unwrap();
    assert_eq!(config, map(json!({"browsing": "on", "extra": [1]})));
    assert_eq!(f.manager.recorded_id("example-PRESENCE").unwrap(), id);

    let bare = fixture(false, true);
    let (_, config) = bare.manager.plain_config("example-presence").unwrap();
    assert!(config.is_empty());
    assert!(matches!(
        bare.manager.plain_config("nope"),
        Err(ExtensionError::NotFound(_))
    ));
}
