use serde_json::{Value, json};

use super::*;

fn schema() -> Value {
    json!({
        "type": "object",
        "required": ["host"],
        "properties": {
            "host": {"type": "string", "minLength": 1, "pattern": "^[a-z.]+$"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 8080},
            "mode": {"enum": ["fast", "safe"], "default": "safe"},
            "token": {"type": "string", "format": "secret"},
            "tags": {"type": "array", "items": {"type": "string", "maxLength": 3}},
            "nested": {"type": "object", "properties": {
                "on": {"type": "boolean", "default": true},
                "key": {"type": "string", "format": "secret"},
                "a/b": {"type": "number"}
            }}
        }
    })
}

#[test]
fn a_fitting_value_has_no_problems() {
    let value = json!({"host": "nas.local", "port": 80, "token": "s", "extra": 1,
        "tags": ["a"], "nested": {"on": false, "a/b": 1.5}});
    assert!(validate_config(&schema(), &value).is_empty());
    assert!(validate_config(&schema(), &json!({"host": "a", "port": 80.0})).is_empty());
}

#[test]
fn problems_name_their_json_pointer() {
    let value = json!({"port": 70000, "mode": "slow", "tags": ["abcd", 1],
        "nested": {"on": "yes", "a/b": "x"}});
    let found = validate_config(&schema(), &value);
    for expected in [
        "/host: is required",
        "/port: must be at most 65535",
        "/mode: must be one of the listed values",
        "/tags/0: must have at most 3 characters",
        "/tags/1: must be a string",
        "/nested/on: must be a boolean",
        "/nested/a~1b: must be a number",
    ] {
        assert!(
            found.iter().any(|p| p == expected),
            "{expected} in {found:?}"
        );
    }
    let host = validate_config(&schema(), &json!({"host": "UP", "port": 1.5}));
    assert!(
        host.contains(&"/host: must match the pattern".to_owned()),
        "{host:?}"
    );
    assert!(
        host.contains(&"/port: must be an integer".to_owned()),
        "{host:?}"
    );
    let root = validate_config(&schema(), &json!([]));
    assert_eq!(root, ["/: must be an object"]);
}

#[test]
fn an_oversized_value_is_refused() {
    let value = json!({"host": "a", "x": "y".repeat(64 * 1024)});
    assert_eq!(validate_config(&schema(), &value).len(), 1);
}

#[test]
fn defaults_fill_only_what_is_missing() {
    let filled = with_defaults(&schema(), &json!({"port": 1, "nested": {}}));
    assert_eq!(
        filled,
        json!({"port": 1, "mode": "safe", "nested": {"on": true}})
    );
    let empty = with_defaults(&schema(), &json!({}));
    assert_eq!(empty, json!({"port": 8080, "mode": "safe"}));
}

#[test]
fn secrets_are_stripped_at_any_depth() {
    let value = json!({"host": "a", "token": "s1", "nested": {"key": "s2", "on": true}});
    let stripped = without_secrets(&schema(), &value);
    assert_eq!(stripped, json!({"host": "a", "nested": {"on": true}}));
}

#[test]
fn a_nullable_integer_takes_null_or_a_bounded_integer() {
    let schema = json!({"type": "object", "properties": {
        "idleHideMinutes": {"type": ["integer", "null"], "minimum": 1, "maximum": 1440}
    }});
    let check = |value: Value| validate_config(&schema, &json!({"idleHideMinutes": value}));
    assert!(check(json!(null)).is_empty());
    assert!(check(json!(30)).is_empty());
    assert_eq!(
        check(json!(0)),
        vec!["/idleHideMinutes: must be at least 1"]
    );
    assert_eq!(
        check(json!(1441)),
        vec!["/idleHideMinutes: must be at most 1440"]
    );
    assert_eq!(
        check(json!("x")),
        vec!["/idleHideMinutes: must be an integer or null"]
    );
}

#[test]
fn the_nullable_fixture_matches() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../protocol/v1/fixtures/config-schema/nullable.json"
    ))
    .unwrap();
    let schema = &fixture["schema"];
    assert_eq!(crate::check_config_schema(schema), Ok(()));
    for case in fixture["cases"].as_array().unwrap() {
        let found = validate_config(schema, &case["value"]);
        assert_eq!(json!(found), case["problems"], "{}", case["value"]);
    }
}
