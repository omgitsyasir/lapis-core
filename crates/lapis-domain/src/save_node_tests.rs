use serde_json::json;

use super::*;

fn game() -> Uuid {
    Uuid::from_u128(7)
}

#[test]
fn canonical_json_sorts_keys_at_every_depth_without_spaces() {
    let value = json!({"b": [1, {"z": null, "a": true}], "a": "x y", "é": 1, "B": 2});
    assert_eq!(
        canonical_json(&value),
        r#"{"B":2,"a":"x y","b":[1,{"a":true,"z":null}],"é":1}"#
    );
}

#[test]
fn a_node_id_ignores_parent_order_and_repeats() {
    let (a, b) = ("a".repeat(64), "b".repeat(64));
    let manifest = "c".repeat(64);
    let one = save_node_id(&game(), &manifest, &[a.clone(), b.clone()]);
    let two = save_node_id(&game(), &manifest, &[b.clone(), a.clone(), a.clone()]);
    assert_eq!(one, two);
    assert_ne!(one, save_node_id(&game(), &manifest, &[a]));
    assert_ne!(one, save_node_id(&Uuid::from_u128(8), &manifest, &[b]));
}

#[test]
fn a_node_id_is_the_blake3_of_the_documented_text() {
    let manifest = "c".repeat(64);
    let parent = "a".repeat(64);
    let text = format!(
        r#"{{"gameId":"{}","manifest":"{manifest}","parents":["{parent}"]}}"#,
        game()
    );
    let expected = blake3::hash(text.as_bytes()).to_hex().to_string();
    assert_eq!(save_node_id(&game(), &manifest, &[parent]), expected);
    assert_eq!(save_node_id(&game(), &manifest, &[]).len(), 64);
}

fn file(rule: &str, path: &str, category: SnapshotCategory) -> ManifestFile {
    ManifestFile {
        rule: rule.into(),
        path: path.into(),
        size: 3,
        blake3: "d".repeat(64),
        category,
    }
}

#[test]
fn a_manifest_is_ordered_and_omits_the_category_of_saves() {
    let manifest = SnapshotManifest {
        files: vec![
            file("r2", "a", SnapshotCategory::Config),
            file("r1", "b", SnapshotCategory::Save),
            file("r1", "a", SnapshotCategory::Save),
        ],
    };
    let text = String::from_utf8(manifest.to_canonical_bytes()).unwrap();
    let d = "d".repeat(64);
    let entry = |rule: &str, path: &str, extra: &str| {
        format!(r#"{{"blake3":"{d}"{extra},"path":"{path}","rule":"{rule}","size":3}}"#)
    };
    let expected = format!(
        r#"{{"files":[{},{},{}]}}"#,
        entry("r1", "a", ""),
        entry("r1", "b", ""),
        entry("r2", "a", r#","category":"config""#),
    );
    assert_eq!(text, expected);
    let parsed: SnapshotManifest = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed.files.len(), 3);
    assert_eq!(parsed.files[0].category, SnapshotCategory::Save);
    assert_eq!(parsed.files[2].category, SnapshotCategory::Config);
}

#[test]
fn a_node_value_has_the_shape_of_the_spec() {
    let value = SaveNodeValue {
        game_id: game(),
        parents: vec!["a".repeat(64)],
        manifest: "c".repeat(64),
        device_id: "pc".into(),
        saved_at: "2026-12-15T10:00:05.123Z".parse().unwrap(),
        size_bytes: None,
        playtime_seconds: 60,
        reason: None,
    };
    let json = serde_json::to_value(&value).unwrap();
    assert_eq!(json["savedAt"], "2026-12-15T10:00:05Z");
    assert_eq!(json["sizeBytes"], serde_json::Value::Null);
    assert_eq!(json["reason"], serde_json::Value::Null);
    assert_eq!(json["playtimeSeconds"], 60);
    assert_eq!(json["deviceId"], "pc");
}
