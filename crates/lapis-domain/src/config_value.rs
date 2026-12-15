//! Checking an extension's config against its schema, filling defaults and dropping secrets.
//!
//! The schema must have passed [`check_config_schema`](crate::check_config_schema). As in
//! JSON Schema, properties the schema doesn't list are allowed.

use serde_json::Value;

use crate::config_schema::{MAX_CONFIG_BYTES, compile_pattern, is_secret};

/// The most problems one check reports.
const MAX_PROBLEMS: usize = 100;

/// What is wrong with `value`, each as `<JSON pointer>: <reason>` (like
/// `/port: must be at most 65535`); empty when it fits.
pub fn validate_config(schema: &Value, value: &Value) -> Vec<String> {
    let size = serde_json::to_vec(value).map_or(usize::MAX, |b| b.len());
    if size > MAX_CONFIG_BYTES {
        return vec![format!("/: larger than {MAX_CONFIG_BYTES} bytes")];
    }
    problems(schema, value)
}

/// `value` with every missing property that declares a `default` filled in, also inside
/// nested objects that are there. A property without a default stays absent.
pub fn with_defaults(schema: &Value, value: &Value) -> Value {
    let mut filled = value.clone();
    fill(schema, &mut filled);
    filled
}

/// `value` without any property whose schema has `format: "secret"`, at any depth.
pub fn without_secrets(schema: &Value, value: &Value) -> Value {
    let mut stripped = value.clone();
    strip(schema, &mut stripped);
    stripped
}

pub(crate) fn problems(schema: &Value, value: &Value) -> Vec<String> {
    let mut found = Vec::new();
    check(schema, value, "", &mut found);
    found
}

fn check(schema: &Value, value: &Value, path: &str, found: &mut Vec<String>) {
    if found.len() >= MAX_PROBLEMS {
        return;
    }
    let shown = if path.is_empty() { "/" } else { path };
    let mut say = |reason: String| found.push(format!("{shown}: {reason}"));

    if let Some(kind) = schema.get("type").and_then(Value::as_str)
        && !is_type(value, kind)
    {
        let article = if kind == "object" || kind == "array" || kind == "integer" {
            "an"
        } else {
            "a"
        };
        say(format!("must be {article} {kind}"));
        return;
    }
    if let Some(allowed) = schema.get("enum").and_then(Value::as_array)
        && !allowed.contains(value)
    {
        say("must be one of the listed values".into());
    }
    if let Some(number) = value.as_f64() {
        if let Some(min) = schema.get("minimum").and_then(Value::as_f64)
            && number < min
        {
            say(format!("must be at least {}", show(&schema["minimum"])));
        }
        if let Some(max) = schema.get("maximum").and_then(Value::as_f64)
            && number > max
        {
            say(format!("must be at most {}", show(&schema["maximum"])));
        }
    }
    if let Some(text) = value.as_str() {
        let length = text.chars().count() as u64;
        if let Some(min) = schema.get("minLength").and_then(Value::as_u64)
            && length < min
        {
            say(format!("must have at least {min} characters"));
        }
        if let Some(max) = schema.get("maxLength").and_then(Value::as_u64)
            && length > max
        {
            say(format!("must have at most {max} characters"));
        }
        if let Some(pattern) = schema.get("pattern").and_then(Value::as_str) {
            match compile_pattern(pattern) {
                Ok(regex) if regex.is_match(text) => {}
                Ok(_) => say("must match the pattern".into()),
                Err(reason) => say(reason),
            }
        }
    }
    if let Some(object) = value.as_object() {
        if let Some(names) = schema.get("required").and_then(Value::as_array) {
            for name in names.iter().filter_map(Value::as_str) {
                if !object.contains_key(name) {
                    found.push(format!("{path}/{}: is required", escape(name)));
                }
            }
        }
        if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
            for (name, sub) in properties {
                if let Some(inner) = object.get(name) {
                    check(sub, inner, &format!("{path}/{}", escape(name)), found);
                }
            }
        }
    }
    if let (Some(items), Some(array)) = (schema.get("items"), value.as_array()) {
        for (index, item) in array.iter().enumerate() {
            check(items, item, &format!("{path}/{index}"), found);
        }
    }
}

fn is_type(value: &Value, kind: &str) -> bool {
    match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => {
            value.is_i64() || value.is_u64() || value.as_f64().is_some_and(|n| n.fract() == 0.0)
        }
        "boolean" => value.is_boolean(),
        _ => false,
    }
}

/// A number as the schema wrote it.
fn show(number: &Value) -> String {
    number.to_string()
}

/// A JSON-pointer reference token.
fn escape(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}

fn fill(schema: &Value, value: &mut Value) {
    let properties = schema.get("properties").and_then(Value::as_object);
    let (Some(properties), Some(object)) = (properties, value.as_object_mut()) else {
        return;
    };
    for (name, sub) in properties {
        match object.get_mut(name) {
            Some(present) => fill(sub, present),
            None => {
                if let Some(default) = sub.get("default") {
                    object.insert(name.clone(), default.clone());
                }
            }
        }
    }
}

fn strip(schema: &Value, value: &mut Value) {
    let properties = schema.get("properties").and_then(Value::as_object);
    let (Some(properties), Some(object)) = (properties, value.as_object_mut()) else {
        return;
    };
    for (name, sub) in properties {
        if is_secret(sub) {
            object.remove(name);
        } else if let Some(inner) = object.get_mut(name) {
            strip(sub, inner);
        }
    }
}

#[cfg(test)]
#[path = "config_value_tests.rs"]
mod tests;
