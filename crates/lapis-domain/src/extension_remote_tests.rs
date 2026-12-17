//! The `remote` section: `protocol/v1/lapis-sync.md` §6.1.

use serde_json::{Value, json};

use crate::{CoreError, Dataset, ExtensionManifest, MAX_REMOTE_BLOB_BYTES, RemoteEncryption};

/// The §6.1 example, with a file for its entry point.
fn example() -> Value {
    json!({
        "schemaVersion": 2, "id": "example-remote-store", "version": "1.0.0", "kind": "Remote",
        "displayName": "Example",
        "files": [{"path": "bin/remote.exe", "size": 1, "blake3": "a".repeat(64)}],
        "provides": ["remote:store"],
        "entryPoints": ["bin/remote.exe"], "platforms": ["windows"],
        "remote": {"protocol": 1,
            "datasets": ["library", "playtime", "achievements", "history", "configProfiles", "saves"],
            "maxInstances": 8, "maxBlobBytes": 268_435_456,
            "instanceSchema": {"type": "object", "required": ["bucket"], "properties": {
                "bucket": {"type": "string"},
                "secretAccessKey": {"type": "string", "format": "secret"}}}}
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
    let remote = manifest.remote.as_ref().unwrap();
    assert_eq!(remote.datasets_or_all(), Dataset::SELECTABLE.to_vec());
    assert_eq!(remote.max_instances, Some(8));
    assert_eq!(remote.blob_limit(), MAX_REMOTE_BLOB_BYTES);
    let again: ExtensionManifest =
        serde_json::from_str(&serde_json::to_string(&manifest).unwrap()).unwrap();
    assert_eq!(again, manifest);
}

#[test]
fn everything_but_protocol_and_the_schema_is_optional() {
    let json = with(|m| m["remote"] = json!({"protocol": 1, "instanceSchema": {"type": "object"}}));
    let manifest = parse(json);
    manifest.validate().unwrap();
    let remote = manifest.remote.unwrap();
    assert_eq!(remote.datasets_or_all(), Dataset::SELECTABLE.to_vec());
    assert_eq!(remote.max_instances, None);
    assert_eq!(remote.blob_limit(), 256 * 1024 * 1024);
}

#[test]
fn datasets_and_limits_narrow_what_it_carries() {
    let json = with(|m| {
        m["remote"]["datasets"] = json!(["saves", "playtime"]);
        m["remote"]["maxBlobBytes"] = json!(1000);
    });
    let remote = parse(json).remote.unwrap();
    assert_eq!(
        remote.datasets_or_all(),
        [Dataset::Saves, Dataset::Playtime]
    );
    assert_eq!(remote.blob_limit(), 1000);
}

#[test]
fn each_rule_is_refused_with_its_message() {
    type Case = (&'static str, fn(&mut Value), &'static str);
    let cases: [Case; 14] = [
        (
            "no section",
            |m| {
                m.as_object_mut().unwrap().remove("remote");
            },
            "needs a 'remote' section",
        ),
        (
            "other kind",
            |m| {
                m["kind"] = json!("Companion");
                m["provides"] = json!(["companion:x"]);
            },
            "only for kind Remote",
        ),
        (
            "protocol 2",
            |m| m["remote"]["protocol"] = json!(2),
            "remote.protocol must be 1",
        ),
        (
            "protocol 0",
            |m| m["remote"]["protocol"] = json!(0),
            "remote.protocol must be 1",
        ),
        (
            "bad schema",
            |m| m["remote"]["instanceSchema"] = json!({"type": "array"}),
            "remote/instanceSchema",
        ),
        (
            "schema keyword",
            |m| m["remote"]["instanceSchema"]["properties"]["bucket"] = json!({"oneOf": []}),
            "remote/instanceSchema/properties/bucket",
        ),
        (
            "no datasets",
            |m| m["remote"]["datasets"] = json!([]),
            "remote.datasets is empty",
        ),
        (
            "repeat",
            |m| m["remote"]["datasets"] = json!(["saves", "saves"]),
            "lists 'saves' twice",
        ),
        (
            "zero instances",
            |m| m["remote"]["maxInstances"] = json!(0),
            "maxInstances",
        ),
        (
            "zero blob",
            |m| m["remote"]["maxBlobBytes"] = json!(0),
            "maxBlobBytes",
        ),
        (
            "big blob",
            |m| m["remote"]["maxBlobBytes"] = json!(268_435_457u64),
            "maxBlobBytes",
        ),
        (
            "no entry point",
            |m| {
                m["entryPoints"] = json!([]);
            },
            "needs an entry point",
        ),
        (
            "schema v1",
            |m| m["schemaVersion"] = json!(1),
            "schema version 2",
        ),
        (
            "secret required",
            |m| {
                m["remote"]["instanceSchema"]["required"] = json!(["secretAccessKey"]);
            },
            "secret",
        ),
    ];
    for (name, change, expected) in cases {
        let reason = refused(with(change));
        assert!(reason.contains(expected), "{name}: {reason}");
    }
}

#[test]
fn an_unknown_dataset_fails_to_parse() {
    let json = with(|m| m["remote"]["datasets"] = json!(["library", "stickers"]));
    assert!(serde_json::from_value::<ExtensionManifest>(json).is_err());
    assert!(ExtensionManifest::from_json(b"{}").is_err());
}

#[test]
fn other_kinds_validate_as_before() {
    let mut service = example();
    service["kind"] = json!("Service");
    service["provides"] = json!(["service:store"]);
    service.as_object_mut().unwrap().remove("remote");
    parse(service).validate().unwrap();
}

#[test]
fn a_nested_secret_is_allowed_in_the_instance_schema() {
    let json = with(|m| {
        m["remote"]["instanceSchema"]["properties"]["account"] = json!({
            "type": "object", "properties": {"token": {"type": "string", "format": "secret"}}});
    });
    parse(json).validate().unwrap();
}

#[test]
fn a_manifest_without_encryption_reads_as_none() {
    let manifest = parse(example());
    let remote = manifest.remote.unwrap();
    assert_eq!(remote.encryption, RemoteEncryption::None);
    let json = with(|m| m["remote"]["encryption"] = json!("endToEnd"));
    let remote = parse(json).remote.unwrap();
    assert_eq!(remote.encryption, RemoteEncryption::EndToEnd);
    let json = with(|m| m["remote"]["encryption"] = json!("perInstance"));
    let manifest = parse(json);
    manifest.validate().unwrap();
    let remote = manifest.remote.unwrap();
    assert_eq!(remote.encryption, RemoteEncryption::PerInstance);
    assert_eq!(
        serde_json::to_value(&remote).unwrap()["encryption"],
        "perInstance"
    );
    let json = with(|m| m["remote"]["encryption"] = json!("sometimes"));
    assert!(serde_json::from_value::<ExtensionManifest>(json).is_err());
}

#[test]
fn a_manifest_listing_an_implicit_dataset_is_a_problem() {
    for name in ["identity", "joinMailbox"] {
        let json = with(|m| m["remote"]["datasets"] = json!(["library", name]));
        let reason = refused(json);
        assert!(
            reason.contains(&format!("remote.datasets can't list '{name}'")),
            "{reason}"
        );
    }
}
