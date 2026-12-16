use serde_json::{Map, Value, json};

use super::*;

fn map(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn paths(found: &[ConfigProblem]) -> Vec<&str> {
    found.iter().map(|p| p.path.as_str()).collect()
}

fn game_schema() -> Value {
    json!({
        "type": "object",
        "required": ["line1"],
        "properties": {
            "line1": {"type": "object", "properties": {"template": {"type": "string", "maxLength": 4}}},
            "buttons": {"type": "array", "items": {
                "type": "object", "properties": {"url": {"type": "string", "pattern": "^https://"}}}},
            "note": {"enum": ["a", null]},
            "applicationId": {"type": "string"}
        }
    })
}

#[test]
fn game_settings_report_pointers() {
    let submitted = map(json!({
        "line1": {"template": "too long"},
        "buttons": [{"url": "https://ok"}, {"url": "ftp://x"}]
    }));
    let found = game_settings_problems(&game_schema(), &Map::new(), &submitted);
    assert_eq!(paths(&found), vec!["/buttons/1/url", "/line1/template"]);
}

#[test]
fn game_settings_unknown_and_unchanged_keys() {
    let schema = game_schema();
    let found = game_settings_problems(&schema, &Map::new(), &map(json!({"x": 1})));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].to_string(), "/x: is not a game setting");

    let merged = map(json!({"x": 1, "line1": {"template": "too long"}}));
    assert!(game_settings_problems(&schema, &merged, &merged).is_empty());
    let changed = map(json!({"x": 1, "line1": {"template": "too long!"}}));
    assert_eq!(
        paths(&game_settings_problems(&schema, &merged, &changed)),
        vec!["/line1/template"]
    );

    let empty_key = game_settings_problems(&schema, &Map::new(), &map(json!({"": 1})));
    assert_eq!(empty_key[0].to_string(), "/: invalid key");
}

#[test]
fn game_settings_ignore_root_required_and_check_null() {
    let schema = game_schema();
    assert!(game_settings_problems(&schema, &Map::new(), &Map::new()).is_empty());
    assert!(game_settings_problems(&schema, &Map::new(), &map(json!({"note": null}))).is_empty());
    let found = game_settings_problems(&schema, &Map::new(), &map(json!({"applicationId": null})));
    assert_eq!(paths(&found), vec!["/applicationId"]);
}

#[test]
fn config_changes_skip_unchanged_keys() {
    let schema = json!({"type": "object", "required": ["host"], "properties": {
        "host": {"type": "string"}, "port": {"type": "integer", "maximum": 10}}});
    let stored = json!({"host": "h", "port": 99});
    let same = json!({"host": "h", "port": 99});
    assert!(config_change_problems(&schema, &stored, &same).is_empty());
    let changed = json!({"host": "h", "port": 98});
    assert_eq!(
        paths(&config_change_problems(&schema, &stored, &changed)),
        vec!["/port"]
    );
    let missing = json!({"port": 99});
    assert_eq!(
        paths(&config_change_problems(&schema, &stored, &missing)),
        vec!["/host"]
    );
    let root = config_change_problems(&schema, &stored, &json!([]));
    assert_eq!(root[0].to_string(), "/: must be an object");
    let big = json!({"host": "x".repeat(MAX_CONFIG_BYTES)});
    assert_eq!(
        paths(&config_change_problems(&schema, &stored, &big)),
        vec!["/"]
    );
}
