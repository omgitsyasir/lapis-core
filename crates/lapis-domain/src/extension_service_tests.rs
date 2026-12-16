//! The `service` section: `protocol/v1/lapis-sync.md` §7.

use serde_json::{Value, json};

use crate::{CoreError, ExtensionManifest, ServiceStart};

/// The §7 example, with a file for its entry point.
fn example() -> Value {
    json!({
        "schemaVersion": 2, "id": "example-service", "version": "1.0.0", "kind": "Service",
        "displayName": "Example",
        "files": [{"path": "bin/service.exe", "size": 1, "blake3": "a".repeat(64)}],
        "provides": ["service:example"],
        "entryPoints": ["bin/service.exe"], "platforms": ["windows"],
        "service": {"start": "demand"}
    })
}

fn with(change: impl FnOnce(&mut Value)) -> Value {
    let mut manifest = example();
    change(&mut manifest);
    manifest
}

fn parse(json: Value) -> ExtensionManifest {
    serde_json::from_value(json).unwrap()
}

fn refused(json: Value) -> String {
    match parse(json).validate() {
        Err(CoreError::InvalidManifest(reason)) => reason,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_documented_example_loads() {
    let manifest = parse(example());
    manifest.validate().unwrap();
    assert_eq!(manifest.service_start(), Some(ServiceStart::Demand));
    let again: ExtensionManifest =
        serde_json::from_str(&serde_json::to_string(&manifest).unwrap()).unwrap();
    assert_eq!(again, manifest);
}

#[test]
fn the_section_is_optional_and_start_defaults_to_open() {
    let without = parse(with(|m| {
        m.as_object_mut().unwrap().remove("service");
    }));
    without.validate().unwrap();
    assert_eq!(without.service_start(), Some(ServiceStart::Open));

    let empty = parse(with(|m| m["service"] = json!({})));
    empty.validate().unwrap();
    assert_eq!(empty.service_start(), Some(ServiceStart::Open));
    let open = parse(with(|m| m["service"] = json!({"start": "open"})));
    assert_eq!(open.service_start(), Some(ServiceStart::Open));
}

#[test]
fn an_unknown_start_value_does_not_parse() {
    let result = serde_json::from_value::<ExtensionManifest>(with(|m| {
        m["service"]["start"] = json!("later");
    }));
    assert!(result.is_err());
}

#[test]
fn other_kinds_have_no_service_start() {
    let manifest = parse(with(|m| {
        m["kind"] = json!("Companion");
        m["provides"] = json!(["companion:example"]);
        m.as_object_mut().unwrap().remove("service");
    }));
    manifest.validate().unwrap();
    assert_eq!(manifest.service_start(), None);
}

#[test]
fn a_version_1_service_or_one_without_an_entry_point_is_refused() {
    let v1 = refused(with(|m| m["schemaVersion"] = json!(1)));
    assert_eq!(v1, "kind Service needs schema version 2");
    let none = refused(with(|m| m["entryPoints"] = json!([])));
    assert_eq!(none, "kind Service needs an entry point");
}

#[test]
fn a_service_section_on_another_kind_is_refused() {
    for (kind, prefix) in [("Overlay", "overlay"), ("Remote", "remote")] {
        let reason = refused(with(|m| {
            m["kind"] = json!(kind);
            m["provides"] = json!([format!("{prefix}:example")]);
        }));
        assert_eq!(reason, "service is only for kind Service", "{kind}");
    }
}

#[test]
fn events_are_checked_against_their_pattern() {
    let ok = parse(with(|m| {
        m["service"]["events"] = json!(["game.started", "a", "x1.Y2"])
    }));
    ok.validate().unwrap();
    assert_eq!(ok.service.unwrap().events.len(), 3);

    let long = "a".repeat(65);
    for bad in [
        "",
        "Game",
        "1game",
        "game started",
        "game-started",
        "ünï",
        long.as_str(),
    ] {
        let reason = refused(with(|m| m["service"]["events"] = json!([bad])));
        assert!(reason.starts_with("service.events:"), "{bad}: {reason}");
    }
    let edge = "a".repeat(64);
    parse(with(|m| m["service"]["events"] = json!([edge])))
        .validate()
        .unwrap();
}

#[test]
fn the_section_is_left_out_when_absent_and_events_when_empty() {
    let mut manifest = parse(example());
    manifest.service = None;
    let written = serde_json::to_value(&manifest).unwrap();
    assert!(written.get("service").is_none());

    manifest.service = Some(crate::ServiceManifest::default());
    let written = serde_json::to_value(&manifest).unwrap();
    assert_eq!(written["service"], json!({"start": "open"}));
}

#[test]
fn library_permission_parses() {
    let manifest = parse(with(|m| m["permissions"] = json!(["library"])));
    manifest.validate().unwrap();
    assert!(manifest.permissions.contains(&crate::Permission::Library));
    assert_eq!(crate::Permission::Library.name(), "library");

    let unknown = parse_result(with(|m| m["permissions"] = json!(["nope"])));
    assert!(unknown.is_err());
}

fn parse_result(json: Value) -> Result<ExtensionManifest, serde_json::Error> {
    serde_json::from_value(json)
}

#[test]
fn known_service_events() {
    for name in crate::SERVICE_EVENTS {
        assert!(crate::is_known_service_event(name), "{name}");
    }
    assert_eq!(crate::SERVICE_EVENTS.len(), 9);
    assert!(!crate::is_known_service_event("fooBar"));
    let manifest = parse(with(|m| {
        m["service"] = json!({"events": ["runStarted", "fooBar"]});
    }));
    manifest.validate().unwrap();
    assert_eq!(manifest.service_events(), ["runStarted", "fooBar"]);
}
