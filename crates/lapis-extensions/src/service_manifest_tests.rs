//! The `service` section against the loader and the published schema.

use lapis_domain::{Os, ServiceStart};
use serde_json::{Value, json};

use crate::MANIFEST_NAME;
use crate::load::discover;
use crate::test_support::{at, write};

const SCHEMA: &str = include_str!("../../../protocol/v1/lapis-extension.schema.json");

/// The manifest of `protocol/v1/lapis-sync.md` section 7, with a file for its entry point.
fn example() -> Value {
    json!({
        "schemaVersion": 2, "id": "example-service", "version": "1.0.0", "kind": "Service",
        "displayName": "Example service",
        "files": [{"path": "bin/service.exe", "size": 1, "blake3": lapis_fs::hash_bytes(b"x")}],
        "provides": ["service:example"], "entryPoints": ["bin/service.exe"],
        "platforms": ["windows"],
        "service": {"start": "demand", "events": ["game.started"]}
    })
}

fn errors_of(instance: &Value) -> Vec<String> {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    validator
        .iter_errors(instance)
        .map(|e| e.to_string())
        .collect()
}

fn load(manifest: &Value) -> crate::load::Discovery {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("example-service/1.0.0");
    write(&folder.join("bin/service.exe"), b"x");
    write(
        &folder.join(MANIFEST_NAME),
        &serde_json::to_vec(manifest).unwrap(),
    );
    discover(&[dir.path().to_path_buf()], Os::Windows, at(1))
}

#[test]
fn the_example_loads_and_passes_the_published_schema() {
    let example = example();
    assert_eq!(errors_of(&example), Vec::<String>::new());
    let found = load(&example);
    assert_eq!(found.packages.len(), 1);
    let manifest = &found.packages[0].manifest;
    assert_eq!(manifest.service_start(), Some(ServiceStart::Demand));

    let mut bare = example;
    bare.as_object_mut().unwrap().remove("service");
    assert_eq!(errors_of(&bare), Vec::<String>::new());
    assert_eq!(load(&bare).packages.len(), 1);
}

#[test]
fn the_published_schema_refuses_what_the_loader_refuses_about_service() {
    let refused = |change: fn(&mut Value)| {
        let mut manifest = example();
        change(&mut manifest);
        assert!(!errors_of(&manifest).is_empty(), "{manifest}");
        let found = load(&manifest);
        assert!(found.packages.is_empty(), "{manifest}");
        assert_eq!(found.errors.len(), 1, "{manifest}");
    };
    refused(|m| m["entryPoints"] = json!([]));
    refused(|m| m["service"]["start"] = json!("later"));
    refused(|m| m["service"]["events"] = json!(["Bad"]));
    refused(|m| m["service"]["events"] = json!(["a".repeat(65)]));
    refused(|m| {
        m["kind"] = json!("Overlay");
        m["provides"] = json!(["overlay:x"]);
    });
}

#[test]
fn the_schema_is_closed_about_service_members_the_loader_ignores() {
    let mut manifest = example();
    manifest["service"]["extra"] = json!(1);
    assert!(!errors_of(&manifest).is_empty());
    assert_eq!(load(&manifest).packages.len(), 1);
}

#[test]
fn the_published_schema_refuses_a_service_section_on_a_remote() {
    let mut remote = json!({
        "schemaVersion": 2, "id": "example-remote", "version": "1.0.0", "kind": "Remote",
        "displayName": "Example", "provides": ["remote:store"], "entryPoints": ["bin/r.exe"],
        "remote": {"protocol": 1, "instanceSchema": {"type": "object"}}
    });
    assert_eq!(errors_of(&remote), Vec::<String>::new());
    remote["service"] = json!({"start": "open"});
    assert!(!errors_of(&remote).is_empty());
}

#[test]
fn a_version_1_service_is_a_load_error_that_says_why() {
    let mut old = example();
    old["schemaVersion"] = json!(1);
    let found = load(&old);
    assert!(found.packages.is_empty());
    assert!(
        found.errors[0]
            .message
            .contains("kind Service needs schema version 2"),
        "{}",
        found.errors[0].message
    );
    let mut bare = example();
    bare["entryPoints"] = json!([]);
    let found = load(&bare);
    assert!(
        found.errors[0]
            .message
            .contains("kind Service needs an entry point"),
        "{}",
        found.errors[0].message
    );
}
