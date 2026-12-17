use serde_json::{Value, json};

use super::*;

fn refused(schema: Value) -> String {
    check_config_schema(&schema).unwrap_err()
}

fn server() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "title": "Server",
        "required": ["host"],
        "properties": {
            "host": {"type": "string", "minLength": 1, "maxLength": 255, "pattern": "^[a-z.]+$"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 8080},
            "mode": {"enum": ["fast", "safe"], "default": "safe", "description": "How"},
            "token": {"type": "string", "format": "secret"},
            "tags": {"type": "array", "items": {"type": "string"}},
            "nested": {"type": "object", "properties": {"on": {"type": "boolean"}}}
        }
    })
}

#[test]
fn the_subset_is_accepted() {
    check_config_schema(&server()).unwrap();
    check_config_schema(&json!({"type": "object"})).unwrap();
}

#[test]
fn the_root_must_be_an_object_schema() {
    assert!(refused(json!({"type": "string"})).starts_with("configSchema:"));
    assert!(refused(json!([])).starts_with("configSchema:"));
}

#[test]
fn keywords_outside_the_subset_name_their_path() {
    let mut schema = server();
    schema["properties"]["port"]["oneOf"] = json!([]);
    assert_eq!(
        refused(schema),
        "configSchema/properties/port: unsupported keyword 'oneOf'"
    );
    for keyword in ["$ref", "$defs", "additionalProperties", "allOf", "const"] {
        let schema = json!({"type": "object", keyword: {}});
        assert!(refused(schema).contains(keyword), "{keyword}");
    }
    let nested = json!({"type": "object", "properties": {"a": {"$schema": "x"}}});
    assert!(refused(nested).starts_with("configSchema/properties/a:"));
}

#[test]
fn values_and_types_are_checked() {
    let cases = [
        json!({"type": "object", "properties": {"a": {"type": "null"}}}),
        json!({"type": "object", "properties": {"a": {"type": "string", "minimum": 1}}}),
        json!({"type": "object", "properties": {"a": {"type": "number", "minLength": 1}}}),
        json!({"type": "object", "properties": {"a": {"type": "string", "minLength": -1}}}),
        json!({"type": "object", "properties": {"a": {"enum": []}}}),
        json!({"type": "object", "properties": {"a": {"type": "string", "format": "email"}}}),
        json!({"type": "object", "properties": {"a": {"type": "string", "items": {}}}}),
        json!({"type": "object", "properties": {"a": {"description": 3}}}),
        json!({"type": "object", "required": ["b"], "properties": {"a": {}}}),
        json!({"type": "object", "required": ["a", "a"], "properties": {"a": {}}}),
    ];
    for schema in cases {
        assert!(check_config_schema(&schema).is_err(), "{schema}");
    }
}

#[test]
fn a_pattern_must_compile_within_limits() {
    let with = |pattern: &str| {
        json!({"type": "object", "properties": {
            "a": {"type": "string", "pattern": pattern}
        }})
    };
    let reason = refused(with("("));
    assert!(
        reason.starts_with("configSchema/properties/a: pattern"),
        "{reason}"
    );
    assert!(refused(with(&"a".repeat(1025))).contains("longer"));
    // Lookaround isn't Rust regex syntax.
    assert!(check_config_schema(&with("(?=a)")).is_err());
    check_config_schema(&with("^[0-9]{4}$")).unwrap();
}

#[test]
fn secrets_are_never_required_defaulted_or_in_items() {
    let required = json!({"type": "object", "required": ["t"], "properties": {
        "t": {"type": "string", "format": "secret"}
    }});
    assert!(refused(required).contains("secret 't' can't be required"));
    let defaulted = json!({"type": "object", "properties": {
        "t": {"type": "string", "format": "secret", "default": "x"}
    }});
    assert!(refused(defaulted).contains("default"));
    let listed = json!({"type": "object", "properties": {"l": {"type": "array", "items": {
        "type": "object", "properties": {"t": {"type": "string", "format": "secret"}}
    }}}});
    assert!(refused(listed).contains("items"));
}

#[test]
fn a_default_must_fit_its_own_schema() {
    let schema = json!({"type": "object", "properties": {
        "port": {"type": "integer", "maximum": 10, "default": 11}
    }});
    let reason = refused(schema);
    assert!(
        reason.starts_with("configSchema/properties/port: default"),
        "{reason}"
    );
}

#[test]
fn depth_and_size_are_bounded() {
    let mut schema = json!({"type": "object"});
    for _ in 0..17 {
        schema = json!({"type": "object", "properties": {"a": schema}});
    }
    assert!(refused(schema).contains("deeper"));
    let long = "x".repeat(MAX_CONFIG_BYTES);
    let big = json!({"type": "object", "description": long});
    assert!(refused(big).contains("larger"));
}

#[test]
fn game_settings_schema_refuses_secret() {
    let ok = json!({"type": "object", "properties": {"a": {"type": "string"}}});
    check_game_settings_schema(&ok).unwrap();
    let secret =
        json!({"type": "object", "properties": {"a": {"type": "string", "format": "secret"}}});
    let reason = check_game_settings_schema(&secret).unwrap_err();
    assert_eq!(
        reason,
        "gameSettingsSchema/properties/a: a secret can't be a game setting"
    );
    check_config_schema(&secret).unwrap();
    let bad = json!({"type": "object", "properties": {"a": {"oneOf": []}}});
    assert!(
        check_game_settings_schema(&bad)
            .unwrap_err()
            .starts_with("gameSettingsSchema/")
    );
}

fn with_field(field: Value) -> Value {
    json!({"type": "object", "properties": {"field": field}})
}

#[test]
fn a_scalar_type_may_be_paired_with_null_and_keeps_its_keywords() {
    for field in [
        json!({"type": ["integer", "null"], "minimum": 1, "maximum": 1440, "default": null}),
        json!({"type": ["null", "number"], "minimum": 0.5}),
        json!({"type": ["string", "null"], "maxLength": 8, "default": "ok"}),
        json!({"type": ["boolean", "null"]}),
    ] {
        assert_eq!(
            check_config_schema(&with_field(field.clone())),
            Ok(()),
            "{field}"
        );
    }
}

#[test]
fn other_type_arrays_are_refused() {
    for kinds in [
        json!(["object", "null"]),
        json!(["array", "null"]),
        json!(["integer", "string"]),
        json!(["null", "null"]),
        json!(["integer"]),
        json!(["integer", "null", "string"]),
        json!("null"),
    ] {
        let schema = with_field(json!({"type": kinds}));
        let error = check_config_schema(&schema).unwrap_err();
        assert!(error.contains("unsupported type"), "{kinds}: {error}");
    }
}

#[test]
fn a_nullable_default_must_fit() {
    let schema = with_field(json!({"type": ["integer", "null"], "minimum": 1, "default": 0}));
    let error = check_config_schema(&schema).unwrap_err();
    assert!(error.contains("default doesn't fit"), "{error}");
}
