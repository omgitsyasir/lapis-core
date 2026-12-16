use serde_json::{Value, json};

use crate::{CoreError, ExtensionManifest};

fn manifest(version: u32, schema: Value) -> ExtensionManifest {
    serde_json::from_value(json!({
        "schemaVersion": version,
        "id": "example-presence",
        "version": "1.0.0",
        "kind": "Overlay",
        "displayName": "Presence",
        "files": [{"path": "f/api.dll", "size": 1, "blake3": "a".repeat(64)}],
        "provides": ["overlay:x"],
        "permissions": ["gameFiles"],
        "overlay": {"replace": [{"target": "api.dll", "source": "f/api.dll"}]},
        "configSchema": {"type": "object", "properties": {"line1": {"type": "string"}}},
        "gameSettingsSchema": schema
    }))
    .unwrap()
}

fn refused(manifest: &ExtensionManifest) -> String {
    match manifest.validate() {
        Err(CoreError::InvalidManifest(reason)) => reason,
        other => panic!("{other:?}"),
    }
}

#[test]
fn game_settings_schema_rules() {
    let good = json!({"type": "object", "properties": {
        "line1": {"type": "string"}, "applicationId": {"type": "string"}}});
    manifest(2, good.clone()).validate().unwrap();

    let secret = json!({"type": "object", "properties": {
        "token": {"type": "string", "format": "secret"}}});
    assert!(refused(&manifest(2, secret)).starts_with("gameSettingsSchema/properties/token"));

    let keyword = json!({"type": "object", "properties": {"x": {"oneOf": []}}});
    assert!(refused(&manifest(2, keyword)).contains("gameSettingsSchema"));

    assert_eq!(
        refused(&manifest(1, good)),
        "configSchema needs schema version 2"
    );
}

#[test]
fn game_settings_schema_alone_needs_version_2() {
    let mut m = manifest(1, json!({"type": "object"}));
    m.config_schema = None;
    assert_eq!(refused(&m), "gameSettingsSchema needs schema version 2");
}

#[test]
fn game_settings_schema_round_trips() {
    let m = manifest(2, json!({"type": "object"}));
    let back: ExtensionManifest =
        serde_json::from_value(serde_json::to_value(&m).unwrap()).unwrap();
    assert_eq!(back, m);
}
