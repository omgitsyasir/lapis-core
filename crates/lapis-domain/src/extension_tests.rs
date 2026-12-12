use super::*;

const JSON: &str = r#"{
  "id": "lapis.presets",
  "version": "1.0.0",
  "kind": "Preset",
  "displayName": "Presets",
  "files": [{ "path": "data/saves.json", "size": 2, "blake3": "HASH" }],
  "entryPoints": [],
  "platforms": []
}"#;

fn manifest() -> ExtensionManifest {
    serde_json::from_str(&JSON.replace("HASH", &"a".repeat(64))).unwrap()
}

#[test]
fn reads_v1_and_round_trips() {
    let manifest = manifest();
    assert_eq!(manifest.schema_version, 1);
    assert_eq!(manifest.kind, ExtensionKind::Preset);
    manifest.validate().unwrap();
    assert!(!manifest.is_executable());

    let json = serde_json::to_string(&manifest).unwrap();
    assert!(json.contains("\"schemaVersion\":1"));
    assert_eq!(
        serde_json::from_str::<ExtensionManifest>(&json).unwrap(),
        manifest
    );
}

#[test]
fn anything_that_can_run_is_executable() {
    let mut script = manifest();
    script.files[0].path = "hook.PS1".into();
    assert!(script.is_executable());

    let mut overlay = manifest();
    overlay.kind = ExtensionKind::Overlay;
    assert!(overlay.is_executable());
}

#[test]
fn refuses_unsafe_or_malformed_manifests() {
    let breakers: [fn(&mut ExtensionManifest); 8] = [
        |m| m.schema_version = 2,
        |m| m.id = "..".into(),
        |m| m.version = "1/2".into(),
        |m| m.files[0].path = "../escape".into(),
        |m| m.files[0].path = "C:/windows".into(),
        |m| m.files[0].blake3 = "zz".into(),
        |m| m.files.push(m.files[0].clone()),
        |m| m.entry_points = vec!["missing.dll".into()],
    ];

    for (index, breaker) in breakers.iter().enumerate() {
        let mut broken = manifest();
        breaker(&mut broken);
        assert!(broken.validate().is_err(), "case {index} should be refused");
    }
}
