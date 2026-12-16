//! `overlay.prepare`, `overlay.prepareOptional` and `replace[].arch`.

use serde_json::{Value, json};

use crate::{CoreError, ExtensionManifest, MachineArch};

fn manifest(schema: u32, overlay: Value, entry: bool) -> ExtensionManifest {
    let entry_points: Vec<&str> = if entry { vec!["bin/prep.exe"] } else { vec![] };
    let json = json!({
        "schemaVersion": schema,
        "id": "lapis.prep",
        "version": "1.0.0",
        "kind": "Overlay",
        "displayName": "Prep",
        "files": [
            {"path": "f/a32.dll", "size": 1, "blake3": "a".repeat(64)},
            {"path": "f/a64.dll", "size": 1, "blake3": "b".repeat(64)},
            {"path": "bin/prep.exe", "size": 1, "blake3": "c".repeat(64)}
        ],
        "entryPoints": entry_points,
        "provides": ["overlay:x"],
        "permissions": ["gameFiles"],
        "overlay": overlay
    });
    serde_json::from_value(json).unwrap()
}

fn plain() -> Value {
    json!([{"target": "api.dll", "source": "f/a32.dll"}])
}

fn invalid(manifest: &ExtensionManifest) -> String {
    match manifest.validate() {
        Err(CoreError::InvalidManifest(reason)) => reason,
        other => panic!("{other:?}"),
    }
}

#[test]
fn prepare_needs_an_entry_point() {
    let overlay = json!({"replace": plain(), "prepare": true});
    assert!(invalid(&manifest(2, overlay.clone(), false)).contains("entry point"));
    let ok = manifest(2, overlay, true);
    ok.validate().unwrap();
    let rules = ok.overlay.as_ref().unwrap();
    assert!(rules.prepare && !rules.prepare_optional);
    let json = serde_json::to_value(&ok).unwrap();
    assert_eq!(json["overlay"]["prepare"], true);
    assert!(json["overlay"].get("prepareOptional").is_none());
}

#[test]
fn prepare_optional_needs_prepare() {
    let overlay = json!({"replace": plain(), "prepareOptional": true});
    assert!(invalid(&manifest(2, overlay, true)).contains("prepareOptional"));
    let both = json!({"replace": plain(), "prepare": true, "prepareOptional": true});
    let ok = manifest(2, both, true);
    ok.validate().unwrap();
    let json = serde_json::to_value(&ok).unwrap();
    assert_eq!(json["overlay"]["prepareOptional"], true);
}

#[test]
fn prepare_and_arch_need_schema_version_2() {
    let arch = json!({"replace": [{"target": "api.dll", "source": "f/a32.dll", "arch": "x86"}]});
    for overlay in [
        json!({"replace": plain(), "prepare": true}),
        json!({"replace": plain(), "prepare": true, "prepareOptional": true}),
        arch.clone(),
    ] {
        assert!(invalid(&manifest(1, overlay, true)).contains("schema version 2"));
    }
    manifest(2, arch, false).validate().unwrap();
}

#[test]
fn one_rule_per_target_and_arch() {
    let two = json!({"replace": [
        {"target": "api.dll", "source": "f/a32.dll", "arch": "x86"},
        {"target": "API.dll", "source": "f/a64.dll", "arch": "x86_64"}
    ]});
    manifest(2, two, false).validate().unwrap();

    let twice = json!({"replace": [
        {"target": "api.dll", "source": "f/a32.dll", "arch": "x86"},
        {"target": "API.DLL", "source": "f/a64.dll", "arch": "x86"}
    ]});
    assert!(invalid(&manifest(2, twice, false)).contains("twice"));

    let mixed = json!({"replace": [
        {"target": "api.dll", "source": "f/a32.dll"},
        {"target": "api.dll", "source": "f/a64.dll", "arch": "x86_64"}
    ]});
    assert!(invalid(&manifest(2, mixed, false)).contains("mixes"));
}

#[test]
fn arch_round_trips_with_its_wire_names() {
    for (arch, name) in [
        (MachineArch::X86, "x86"),
        (MachineArch::X86_64, "x86_64"),
        (MachineArch::Arm64, "arm64"),
    ] {
        assert_eq!(serde_json::to_value(arch).unwrap(), name);
        assert_eq!(arch.name(), name);
        let back: MachineArch = serde_json::from_value(json!(name)).unwrap();
        assert_eq!(back, arch);
    }
    assert!(serde_json::from_value::<MachineArch>(json!("x64")).is_err());

    let plain = manifest(2, json!({"replace": plain()}), false);
    let json = serde_json::to_value(&plain).unwrap();
    assert!(json["overlay"]["replace"][0].get("arch").is_none());
    assert!(json["overlay"].get("prepare").is_none());
}
