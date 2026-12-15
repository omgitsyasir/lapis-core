use serde_json::{Value, json};

use super::*;
use crate::validate_config;

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "host": {"type": "string"},
            "webApiKey": {"type": "string", "format": "secret"},
            "a": {"type": "object", "properties": {
                "b": {"type": "string", "format": "secret", "minLength": 2},
                "plain": {"type": "string"}
            }},
            "odd~/name": {"type": "string", "format": "secret"},
            "list": {"type": "array", "items": {"type": "string"}}
        }
    })
}

#[test]
fn pointers_find_top_level_and_nested_secrets_with_escapes() {
    let mut found = secret_pointers(&schema());
    found.sort();
    assert_eq!(found, ["/a/b", "/odd~0~1name", "/webApiKey"]);
}

#[test]
fn pointers_ignore_plain_fields_and_schemas_without_properties() {
    let plain = json!({"type": "object", "properties": {"x": {"type": "string"}}});
    assert!(secret_pointers(&plain).is_empty());
    assert!(secret_pointers(&json!({"type": "object"})).is_empty());
}

#[test]
fn split_returns_set_cleared_and_leaves_absent_out() {
    let value = json!({"host": "h", "webApiKey": "k1", "a": {"b": null, "plain": "p"}});
    let (copy, mut changes) = split_secrets(&schema(), &value);
    changes.sort();
    assert_eq!(
        changes,
        vec![
            ("/a/b".to_owned(), None),
            ("/webApiKey".to_owned(), Some("k1".to_owned()))
        ]
    );
    assert_eq!(
        copy,
        json!({"host": "h", "webApiKey": "k1", "a": {"plain": "p"}})
    );
}

#[test]
fn split_skips_an_absent_parent_and_keeps_other_values_for_the_check() {
    let (copy, changes) = split_secrets(&schema(), &json!({"host": "h"}));
    assert!(changes.is_empty());
    assert_eq!(copy, json!({"host": "h"}));

    let (copy, changes) = split_secrets(&schema(), &json!({"webApiKey": 5}));
    assert!(changes.is_empty());
    assert_eq!(copy, json!({"webApiKey": 5}));
    assert!(!validate_config(&schema(), &copy).is_empty());
}

#[test]
fn split_keeps_string_secrets_in_the_copy_for_the_check() {
    let (copy, _) = split_secrets(&schema(), &json!({"a": {"b": "x"}}));
    assert!(!validate_config(&schema(), &copy).is_empty());
    assert!(
        crate::without_secrets(&schema(), &copy)["a"]
            .get("b")
            .is_none()
    );
}

#[test]
fn split_keeps_an_empty_string_as_a_set() {
    let (_, changes) = split_secrets(&schema(), &json!({"webApiKey": ""}));
    assert_eq!(
        changes,
        vec![("/webApiKey".to_owned(), Some(String::new()))]
    );
}
