use serde_json::{Value, json};

use super::*;

fn hex(digit: char) -> String {
    digit.to_string().repeat(64)
}

fn op(kind: &str, value: Value) -> Value {
    json!({"kind": kind, "entity": "e", "field": "", "value": value})
}

#[test]
fn a_save_node_refers_to_its_manifest_only() {
    let refs = op_blob_refs(&op(
        "saveNode",
        json!({"manifest": hex('a'), "blob": hex('b'), "parents": []}),
    ));
    assert_eq!(refs.manifests, BTreeSet::from([hex('a')]));
    assert!(refs.blobs.is_empty());
}

#[test]
fn a_config_profile_refers_to_every_file_blob() {
    let refs = op_blob_refs(&op(
        "configProfile",
        json!({"files": [
            {"livePath": "a", "blob": hex('1'), "sizeBytes": 1},
            {"livePath": "b"},
            {"livePath": "c", "blob": hex('2')}
        ]}),
    ));
    assert_eq!(refs.blobs, BTreeSet::from([hex('1'), hex('2')]));
    assert!(refs.manifests.is_empty());
}

#[test]
fn a_game_refers_to_media_anywhere_in_its_value() {
    let refs = op_blob_refs(&op(
        "game",
        json!({"userDetails": {"media": [
            {"blob": hex('c'), "sizeBytes": 5, "mediaType": "image/png"},
            {"blob": hex('d')}
        ], "deep": {"x": [{"blob": hex('e'), "sizeBytes": 9}]}}}),
    ));
    assert_eq!(refs.blobs, BTreeSet::from([hex('c'), hex('e')]));
}

#[test]
fn junk_names_nothing() {
    assert!(op_blob_refs(&op("saveNode", json!({"manifest": "ABC"}))).is_empty());
    assert!(op_blob_refs(&op("saveNode", json!({"manifest": 7}))).is_empty());
    assert!(op_blob_refs(&op("saveNode", Value::Null)).is_empty());
    assert!(op_blob_refs(&op("configProfile", json!({"files": 3}))).is_empty());
    assert!(op_blob_refs(&op("configProfile", json!({"files": [{"blob": hex('A')}]}))).is_empty());
    assert!(op_blob_refs(&op("game", json!({"blob": "zz", "sizeBytes": 1}))).is_empty());
    assert!(op_blob_refs(&op("playtime", json!({"blob": hex('a'), "sizeBytes": 1}))).is_empty());
    assert!(op_blob_refs(&op("future", json!({"manifest": hex('a')}))).is_empty());
    assert!(op_blob_refs(&json!({"kind": "saveNode"})).is_empty());
    assert!(op_blob_refs(&json!(3)).is_empty());
}

fn profile_op(document: Value) -> Value {
    let payload = crate::base64url_encode(document.to_string().as_bytes());
    op(
        "profile",
        json!({"kind": "profile", "userId": "u", "payload": payload, "sig": "s"}),
    )
}

#[test]
fn a_profile_names_its_avatar_and_nothing_else() {
    let named = profile_op(
        json!({"displayName": "A", "avatar": {"hash": hex('a'), "format": "png", "size": 3},
        "storeIds": [{"namespace": "x", "id": hex('b')}]}),
    );
    let refs = op_blob_refs(&named);
    assert_eq!(refs.blobs, BTreeSet::from([hex('a')]));
    assert!(refs.manifests.is_empty());
    assert!(op_blob_refs(&profile_op(json!({"displayName": "A"}))).is_empty());
}

#[test]
fn a_garbled_profile_names_nothing() {
    assert!(op_blob_refs(&profile_op(json!({"avatar": {"hash": "ZZ"}}))).is_empty());
    assert!(op_blob_refs(&profile_op(json!({"avatar": {"hash": hex('A')}}))).is_empty());
    assert!(op_blob_refs(&profile_op(json!({"avatar": 3}))).is_empty());
    assert!(op_blob_refs(&op("profile", json!({"payload": "!!"}))).is_empty());
    assert!(op_blob_refs(&op("profile", json!({"payload": 4}))).is_empty());
    assert!(op_blob_refs(&op("profile", json!({"junk": 1}))).is_empty());
    assert!(
        op_blob_refs(&op(
            "identitySettings",
            json!({"avatar": {"hash": hex('a')}})
        ))
        .is_empty()
    );
}
