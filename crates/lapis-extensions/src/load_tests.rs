use std::fs;

use lapis_domain::ExtensionKind;

use super::*;
use crate::test_support::{LISTED_FILES, PACK_FILES, at, install, listed, manifest, pack, write};

const SCHEMA: &str = include_str!("../../../protocol/v1/lapis-extension.schema.json");

fn scan(roots: &[PathBuf]) -> Discovery {
    discover(roots, Os::Windows, at(1))
}

fn loaded(found: &Discovery) -> Vec<String> {
    found
        .packages
        .iter()
        .map(|p| format!("{}@{}", p.manifest.id, p.manifest.version))
        .collect()
}

#[test]
fn picks_the_highest_good_version_by_semver() {
    let dir = tempfile::tempdir().unwrap();
    for version in ["1.9.0", "1.10.0", "1.10.0-beta", "nightly"] {
        let mut manifest = listed("a");
        manifest.version = version.into();
        install(dir.path(), &manifest, LISTED_FILES);
    }
    write(&dir.path().join("a/2.0.0").join(MANIFEST_NAME), b"{");
    write(&dir.path().join(".staging/1").join(MANIFEST_NAME), b"{");

    let found = scan(&[dir.path().to_path_buf()]);
    assert_eq!(loaded(&found), ["a@1.10.0"]);
    assert_eq!(found.errors.len(), 1);
    assert_eq!(found.errors[0].extension_id, None);
}

#[test]
fn an_earlier_root_wins_and_missing_roots_are_empty() {
    let dir = tempfile::tempdir().unwrap();
    let (user, bundled) = (dir.path().join("user"), dir.path().join("bundled"));
    install(&user, &listed("a"), LISTED_FILES);
    let mut newer = listed("A");
    newer.version = "9.0.0".into();
    install(&bundled, &newer, LISTED_FILES);

    let found = scan(&[dir.path().join("nowhere"), user, bundled]);
    assert_eq!(loaded(&found), ["a@1.0.0"]);
    assert!(found.errors[0].message.starts_with("duplicate"));
}

#[test]
fn refuses_wrong_names_platforms_and_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let renamed = install(dir.path(), &listed("a"), LISTED_FILES);
    fs::rename(&renamed, renamed.with_file_name("9.9.9")).unwrap();

    let mut linux = listed("b");
    linux.platforms = vec!["linux".into()];
    install(dir.path(), &linux, LISTED_FILES);

    let mut huge = listed("c");
    huge.files[0].size = MAX_TOTAL_BYTES + 1;
    install(dir.path(), &huge, LISTED_FILES);

    let padded = vec![b' '; MAX_MANIFEST_BYTES as usize + 1];
    write(&dir.path().join("d/1.0.0").join(MANIFEST_NAME), &padded);

    let found = scan(&[dir.path().to_path_buf()]);
    assert!(found.packages.is_empty());
    assert_eq!(found.errors.len(), 4);
}

#[test]
fn a_companion_passes_the_loader_and_the_published_schema() {
    let dir = tempfile::tempdir().unwrap();
    let files: &[(&str, &[u8])] = &[("bin/hud.exe", b"program")];
    let mut companion = manifest("hud", ExtensionKind::Companion, files);
    companion.entry_points = vec!["bin/hud.exe".into()];
    companion.provides = vec!["companion:hud".into()];
    let folder = install(dir.path(), &companion, files);
    assert!(load(&folder, Os::Windows).is_ok());

    assert_eq!(schema_errors(&folder), Vec::<String>::new());
}

/// What the published v2 schema says against the manifest in `folder`.
fn schema_errors(folder: &Path) -> Vec<String> {
    let written = fs::read(folder.join(MANIFEST_NAME)).unwrap();
    let instance: serde_json::Value = serde_json::from_slice(&written).unwrap();
    let schema: serde_json::Value = serde_json::from_str(SCHEMA).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    validator
        .iter_errors(&instance)
        .map(|error| format!("{}: {error}", error.instance_path()))
        .collect()
}

#[test]
fn every_v2_kind_passes_the_loader_and_the_published_schema() {
    let dir = tempfile::tempdir().unwrap();
    let files: &[(&str, &[u8])] = &[("bin/run.exe", b"program")];
    for (kind, prefix) in [
        (ExtensionKind::Acquisition, "acquisition"),
        (ExtensionKind::MetadataProvider, "metadata"),
        (ExtensionKind::Companion, "companion"),
        (ExtensionKind::Remote, "remote"),
        (ExtensionKind::Service, "service"),
    ] {
        let id = format!("x-{prefix}");
        let mut program = manifest(&id, kind, files);
        program.entry_points = vec!["bin/run.exe".into()];
        program.provides = vec![format!("{prefix}:x")];
        program.remote = (kind == ExtensionKind::Remote).then(crate::test_support::remote_section);
        let folder = install(dir.path(), &program, files);
        assert!(load(&folder, Os::Windows).is_ok(), "{kind:?}");
        assert_eq!(schema_errors(&folder), Vec::<String>::new(), "{kind:?}");
    }
    let overlay = install(dir.path(), &pack("x-overlay", "1.0.0"), PACK_FILES);
    assert!(load(&overlay, Os::Windows).is_ok());
    assert_eq!(schema_errors(&overlay), Vec::<String>::new());

    // The v2 schema refuses a removed kind and another schema version.
    let mut old = serde_json::to_value(listed("old")).unwrap();
    old["kind"] = "Preset".into();
    old["provides"] = serde_json::json!(["preset:old"]);
    let folder = dir.path().join("old/1.0.0");
    write(
        &folder.join(MANIFEST_NAME),
        &serde_json::to_vec(&old).unwrap(),
    );
    assert!(!schema_errors(&folder).is_empty());
}

#[test]
fn a_removed_kind_is_a_load_error_saying_so() {
    let dir = tempfile::tempdir().unwrap();
    let folder = install(dir.path(), &listed("old"), LISTED_FILES);
    let mut old = serde_json::to_value(listed("old")).unwrap();
    old["schemaVersion"] = 1.into();
    old["kind"] = "Preset".into();
    old["provides"] = serde_json::json!(["preset:old"]);
    write(
        &folder.join(MANIFEST_NAME),
        &serde_json::to_vec(&old).unwrap(),
    );

    let found = scan(&[dir.path().to_path_buf()]);
    assert!(found.packages.is_empty());
    assert_eq!(found.errors.len(), 1);
    assert!(
        found.errors[0]
            .message
            .starts_with("unsupported kind 'Preset'"),
        "{}",
        found.errors[0].message
    );
}

#[test]
fn a_config_schema_and_overlay_role_load_and_pass_the_published_schema() {
    let dir = tempfile::tempdir().unwrap();
    let mut emulator = pack("x-emu", "1.0.0");
    if let Some(rules) = emulator.overlay.as_mut() {
        rules.role = lapis_domain::OverlayRole::Emulator;
        rules.emulates = Some("steam".into());
    }
    emulator.config_schema = Some(serde_json::json!({"type": "object", "properties": {
        "port": {"type": "integer", "default": 8080},
        "token": {"type": "string", "format": "secret"}
    }}));
    let folder = install(dir.path(), &emulator, PACK_FILES);
    assert!(load(&folder, Os::Windows).is_ok());
    assert_eq!(schema_errors(&folder), Vec::<String>::new());

    let mut bad = listed("x-bad");
    bad.config_schema = Some(serde_json::json!({"type": "object", "properties": {
        "port": {"oneOf": []}
    }}));
    install(dir.path(), &bad, LISTED_FILES);
    let found = scan(&[dir.path().to_path_buf()]);
    let error = found
        .errors
        .iter()
        .find(|e| e.extension_id.as_deref() == Some("x-bad"));
    let message = &error.unwrap().message;
    assert!(
        message.contains("configSchema/properties/port"),
        "{message}"
    );
}

fn errors_of(instance: &serde_json::Value) -> Vec<String> {
    let schema: serde_json::Value = serde_json::from_str(SCHEMA).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    validator
        .iter_errors(instance)
        .map(|e| e.to_string())
        .collect()
}

/// The manifest of `protocol/v1/lapis-sync.md` section 6.1, with a file for its entry point.
fn remote_example() -> serde_json::Value {
    serde_json::json!({
        "schemaVersion": 2, "id": "example-remote-store", "version": "1.0.0", "kind": "Remote",
        "displayName": "Example remote",
        "files": [{"path": "bin/remote.exe", "size": 1, "blake3": "a".repeat(64)}],
        "provides": ["remote:store"], "entryPoints": ["bin/remote.exe"], "platforms": ["windows"],
        "remote": {"protocol": 1,
            "datasets": ["library", "playtime", "achievements", "history", "configProfiles", "saves"],
            "maxInstances": 8, "maxBlobBytes": 268_435_456,
            "instanceSchema": {"type": "object", "required": ["bucket"], "properties": {
                "bucket": {"type": "string"},
                "secretAccessKey": {"type": "string", "format": "secret"}}}}
    })
}

#[test]
fn the_remote_example_loads_lists_and_passes_the_published_schema() {
    let example = remote_example();
    assert_eq!(errors_of(&example), Vec::<String>::new());

    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("example-remote-store/1.0.0");
    write(&folder.join("bin/remote.exe"), b"x");
    let mut example = example;
    example["files"][0]["blake3"] = lapis_fs::hash_bytes(b"x").into();
    example["files"][0]["size"] = 1.into();
    write(
        &folder.join(MANIFEST_NAME),
        &serde_json::to_vec(&example).unwrap(),
    );

    let found = scan(&[dir.path().to_path_buf()]);
    assert_eq!(loaded(&found), ["example-remote-store@1.0.0"]);
}

#[test]
fn the_published_schema_refuses_what_the_loader_refuses_about_remote() {
    let refused = |change: fn(&mut serde_json::Value)| {
        let mut manifest = remote_example();
        change(&mut manifest);
        assert!(!errors_of(&manifest).is_empty(), "{manifest}");
    };
    refused(|m| {
        m["kind"] = "Overlay".into();
        m["provides"] = serde_json::json!(["overlay:x"]);
    });
    refused(|m| {
        m.as_object_mut().unwrap().remove("remote");
    });
    refused(|m| m["entryPoints"] = serde_json::json!([]));
    refused(|m| m["remote"]["protocol"] = 2.into());
    refused(|m| m["remote"]["maxBlobBytes"] = 268_435_457u64.into());
    refused(|m| m["remote"]["maxBlobBytes"] = 0.into());
    refused(|m| m["remote"]["maxInstances"] = 0.into());
    refused(|m| m["remote"]["datasets"] = serde_json::json!([]));
    refused(|m| m["remote"]["datasets"] = serde_json::json!(["saves", "saves"]));
    refused(|m| m["remote"]["datasets"] = serde_json::json!(["stickers"]));
    refused(|m| m["remote"]["instanceSchema"] = serde_json::json!({"type": "array"}));
}
