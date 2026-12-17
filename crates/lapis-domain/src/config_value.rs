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

/// One thing wrong with a value: where (a JSON pointer, `/` for the whole) and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigProblem {
    pub path: String,
    pub reason: String,
}

impl std::fmt::Display for ConfigProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.reason)
    }
}

pub(crate) fn problems(schema: &Value, value: &Value) -> Vec<String> {
    let found = problems_at(schema, value, "");
    found.iter().map(ToString::to_string).collect()
}

/// What is wrong with `value` as the value at `base` (a pointer, `""` for the root); every
/// path starts with `base`.
pub(crate) fn problems_at(schema: &Value, value: &Value, base: &str) -> Vec<ConfigProblem> {
    let mut found = Vec::new();
    check(schema, value, base, &mut found);
    found
}

fn check(schema: &Value, value: &Value, path: &str, found: &mut Vec<ConfigProblem>) {
    if found.len() >= MAX_PROBLEMS {
        return;
    }
    let shown = if path.is_empty() { "/" } else { path };
    let mut say = |reason: String| {
        found.push(ConfigProblem {
            path: shown.to_owned(),
            reason,
        });
    };

    if let Some((kind, nullable)) = schema_type(schema)
        && !(nullable && value.is_null())
        && !is_type(value, kind)
    {
        let article = if kind == "object" || kind == "array" || kind == "integer" {
            "an"
        } else {
            "a"
        };
        let or_null = if nullable { " or null" } else { "" };
        say(format!("must be {article} {kind}{or_null}"));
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
                    found.push(ConfigProblem {
                        path: format!("{path}/{}", escape(name)),
                        reason: "is required".into(),
                    });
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

/// A schema's `type`: one name, or a name and `"null"` in either order, as `(name, nullable)`.
pub(crate) fn schema_type(schema: &Value) -> Option<(&str, bool)> {
    match schema.get("type")? {
        Value::String(kind) => Some((kind.as_str(), false)),
        Value::Array(kinds) => match kinds.as_slice() {
            [Value::String(kind), Value::String(null)]
            | [Value::String(null), Value::String(kind)]
                if null == "null" && kind != "null" =>
            {
                Some((kind.as_str(), true))
            }
            _ => None,
        },
        _ => None,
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
pub(crate) fn escape(name: &str) -> String {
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
