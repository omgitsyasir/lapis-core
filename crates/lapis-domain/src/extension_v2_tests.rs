//! Schema version 2 fields: `configSchema` and the overlay's `role` / `emulates`.

use serde_json::{Value, json};

use crate::{CoreError, ExtensionManifest, OverlayRole};

fn manifest(extra: Value) -> ExtensionManifest {
    let mut json = json!({
        "schemaVersion": 2,
        "id": "lapis.fetch",
        "version": "1.0.0",
        "kind": "Overlay",
        "displayName": "Fetch",
        "files": [{"path": "f/api.dll", "size": 1, "blake3": "a".repeat(64)}],
        "provides": ["overlay:x"],
        "permissions": ["gameFiles"],
        "overlay": {"replace": [{"target": "api.dll", "source": "f/api.dll"}]}
    });
    if let (Some(base), Some(extra)) = (json.as_object_mut(), extra.as_object()) {
        base.extend(extra.clone());
    }
    serde_json::from_value(json).unwrap()
}

fn with_schema(schema: Value) -> ExtensionManifest {
    manifest(json!({"configSchema": schema}))
}

fn invalid(manifest: &ExtensionManifest) -> String {
    match manifest.validate() {
        Err(CoreError::InvalidManifest(reason)) => reason,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_config_schema_in_the_subset_is_accepted_and_round_trips() {
    let schema = json!({"type": "object", "properties": {
        "port": {"type": "integer", "default": 80},
        "token": {"type": "string", "format": "secret"}
    }});
    let manifest = with_schema(schema.clone());
    manifest.validate().unwrap();
    assert_eq!(manifest.config_schema, Some(schema));
    let json = serde_json::to_string(&manifest).unwrap();
    assert!(json.contains("\"configSchema\""));
    let plain = serde_json::to_string(&self::manifest(json!({}))).unwrap();
    assert!(!plain.contains("configSchema"));
}

#[test]
fn a_config_schema_outside_the_subset_is_an_invalid_manifest() {
    let one_of = with_schema(json!({"type": "object", "properties": {"a": {"oneOf": []}}}));
    assert!(invalid(&one_of).contains("configSchema/properties/a"));
    let pattern =
        json!({"type": "object", "properties": {"a": {"type": "string", "pattern": "("}}});
    assert!(invalid(&with_schema(pattern)).contains("pattern"));
    let secret = json!({"type": "object", "required": ["t"],
        "properties": {"t": {"type": "string", "format": "secret"}}});
    assert!(invalid(&with_schema(secret)).contains("secret"));
    let default = json!({"type": "object", "properties": {"a": {"type": "string", "default": 1}}});
    assert!(invalid(&with_schema(default)).contains("default"));
}

#[test]
fn a_config_schema_needs_schema_version_2() {
    let mut old = with_schema(json!({"type": "object"}));
    old.schema_version = 1;
    assert!(invalid(&old).contains("schema version 2"));
}

#[test]
fn an_overlay_without_role_is_a_patch() {
    let manifest = manifest(json!({}));
    let rules = manifest.overlay.as_ref().unwrap();
    assert_eq!(rules.role, OverlayRole::Patch);
    assert_eq!(rules.emulates, None);
    let json = serde_json::to_value(&manifest).unwrap();
    assert_eq!(json["overlay"]["role"], "patch");
    assert!(json["overlay"].get("emulates").is_none());
}

#[test]
fn an_emulator_role_and_namespace_round_trip() {
    let overlay = json!({"replace": [{"target": "api.dll", "source": "f/api.dll"}],
        "role": "emulator", "emulates": "steam"});
    let manifest = manifest(json!({"overlay": overlay}));
    manifest.validate().unwrap();
    let rules = manifest.overlay.as_ref().unwrap();
    assert_eq!(rules.role, OverlayRole::Emulator);
    assert_eq!(rules.emulates.as_deref(), Some("steam"));
    let back: ExtensionManifest =
        serde_json::from_str(&serde_json::to_string(&manifest).unwrap()).unwrap();
    assert_eq!(back, manifest);

    let modded = json!({"replace": [], "role": "mod"});
    let rules = self::manifest(json!({"overlay": modded})).overlay.unwrap();
    assert_eq!(rules.role, OverlayRole::Mod);
}

#[test]
fn a_bad_emulates_or_role_is_refused() {
    for bad in ["Steam", "", "a b", "a:b", &"a".repeat(65)] {
        let overlay = json!({"replace": [], "emulates": bad});
        let manifest = manifest(json!({"overlay": overlay}));
        assert!(invalid(&manifest).contains("emulates"), "{bad}");
    }
    let overlay = json!({"replace": [], "role": "skin"});
    let json = json!({"schemaVersion": 2, "id": "a", "version": "1", "kind": "Overlay",
        "displayName": "A", "overlay": overlay});
    assert!(serde_json::from_value::<ExtensionManifest>(json).is_err());
}

#[test]
fn a_service_with_the_friends_permission_is_accepted() {
    let manifest: ExtensionManifest = serde_json::from_value(json!({
        "schemaVersion": 2,
        "id": "test.friends",
        "version": "1.0.0",
        "kind": "Service",
        "displayName": "Friends",
        "files": [{"path": "bin/sidecar", "size": 1, "blake3": "a".repeat(64)}],
        "entryPoints": ["bin/sidecar"],
        "provides": ["service:friends"],
        "permissions": ["network", "friends"],
        "service": {"start": "open"}
    }))
    .unwrap();
    manifest.validate().unwrap();
    assert!(manifest.permissions.contains(&crate::Permission::Friends));
    assert_eq!(crate::Permission::Friends.name(), "friends");
}
