use serde_json::json;

use super::*;

fn doc() -> Value {
    json!({
        "id": "g", "canonicalId": "steam:1", "title": "T",
        "artwork": {"images": [{"kind": "Cover", "localPath": "/c/a.png", "thumbPath": "/c/t.png",
                                "remoteUrl": "http://x"}], "logo": null},
        "dlc": [{"name": "D", "header": {"localPath": "/c/h.png", "remoteUrl": "http://h"}}],
        "configProfiles": [{"id": "p"}],
        "user": {"favorite": true, "tags": ["a"]},
        "unknownKey": 1
    })
}

#[test]
fn fields_split_user_and_skip_ids_profiles_and_unknown_keys() {
    let fields = game_fields(&doc());
    let keys: Vec<&str> = fields.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "/artwork",
            "/canonicalId",
            "/dlc",
            "/title",
            "/user/favorite",
            "/user/tags"
        ]
    );
    assert_eq!(fields["/user/favorite"], json!(true));
}

#[test]
fn cache_paths_are_stripped_from_artwork_and_dlc() {
    let fields = game_fields(&doc());
    let text = serde_json::to_string(&fields).unwrap();
    assert!(!text.contains("localPath") && !text.contains("thumbPath"));
    assert!(text.contains("remoteUrl"));
}

#[test]
fn no_change_makes_no_ops_and_a_cache_only_change_neither() {
    let old = game_fields(&doc());
    assert!(diff_fields(Some(&old), &old).is_empty());
    let mut changed = doc();
    changed["artwork"]["images"][0]["localPath"] = json!("/other");
    changed["configProfiles"] = json!([]);
    assert!(diff_fields(Some(&old), &game_fields(&changed)).is_empty());
}

#[test]
fn a_change_makes_one_op_per_field() {
    let old = game_fields(&doc());
    let mut changed = doc();
    changed["title"] = json!("U");
    changed["user"]["favorite"] = json!(false);
    let ops = diff_fields(Some(&old), &game_fields(&changed));
    let fields: Vec<&str> = ops.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(fields, ["/title", "/user/favorite"]);
    assert_eq!(ops[0].1, OpChange::Set(json!("U")));
}

#[test]
fn a_removed_user_key_is_a_tombstone_and_none_old_sets_everything() {
    let old = game_fields(&doc());
    let mut changed = doc();
    changed["user"].as_object_mut().unwrap().remove("tags");
    let ops = diff_fields(Some(&old), &game_fields(&changed));
    assert_eq!(ops, vec![("/user/tags".to_owned(), OpChange::Tombstone)]);
    assert_eq!(diff_fields(None, &old).len(), old.len());
}

#[test]
fn fields_document_inverts_game_fields() {
    let fields = game_fields(&doc());
    let back = fields_document(&fields);
    assert_eq!(game_fields(&back), fields);
    assert_eq!(back["user"]["favorite"], doc()["user"]["favorite"]);
}

#[test]
fn local_media_with_a_size_is_a_blob_reference_in_the_fields() {
    let hex = "cd".repeat(32);
    let mut document = doc();
    document["user"]["cover"] =
        json!({"kind": "local", "path": format!("g/user/{hex}.png"), "sizeBytes": 9});
    document["user"]["logo"] = json!({"kind": "local", "path": format!("g/user/{hex}.png")});
    let fields = game_fields(&document);
    assert_eq!(
        fields["/user/cover"],
        json!({"blob": hex, "sizeBytes": 9, "mediaType": "image/png"})
    );
    // Without a size it can't travel as a reference.
    assert_eq!(fields["/user/logo"]["kind"], "local");
}
