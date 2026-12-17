//! The JSON Schema subset an extension's `configSchema` may use, and its checks.
//!
//! A closed subset of draft 2020-12: `$schema` (root only), `type` (one name, or a scalar type
//! and `"null"`, like `["integer", "null"]`), `properties`, `required`,
//! `enum`, `minimum`, `maximum`, `minLength`, `maxLength`, `pattern`, `items`, `default`,
//! `description`, `title` and `format: "secret"`. Anything else is refused, so nothing can
//! point outside the manifest. `pattern` uses Rust regex syntax (no lookaround or
//! backreferences) and, as in JSON Schema, is not anchored.

use regex::{Regex, RegexBuilder};
use serde_json::{Map, Value};

use crate::config_value::{problems, schema_type};

/// The most bytes a schema, or a config value, may take as JSON.
pub const MAX_CONFIG_BYTES: usize = 64 * 1024;
/// The value of `format` that marks a field as secret: never stored, never written to a file.
pub const SECRET_FORMAT: &str = "secret";
/// How deep schemas may nest.
const MAX_DEPTH: usize = 16;
/// The longest `pattern`, in bytes.
const MAX_PATTERN: usize = 1024;
/// How much memory a compiled `pattern` may use.
const PATTERN_SIZE_LIMIT: usize = 1 << 20;
const TYPES: &[&str] = &["object", "array", "string", "number", "integer", "boolean"];
/// The types that may be paired with `"null"` in a `type` array.
const NULLABLE: &[&str] = &["string", "number", "integer", "boolean"];

/// Whether `schema` is a config schema core can check. The error names the schema path,
/// like `configSchema/properties/port: unsupported keyword 'oneOf'`.
pub fn check_config_schema(schema: &Value) -> Result<(), String> {
    check_schema(schema, "configSchema", true)
}

/// Whether `schema` is a game-settings schema core can check: the config dialect and limits,
/// except that `format: "secret"` is refused. The error names the path, like
/// `gameSettingsSchema/properties/line1: unsupported keyword 'oneOf'`.
pub fn check_game_settings_schema(schema: &Value) -> Result<(), String> {
    check_schema(schema, "gameSettingsSchema", false)
}

fn check_schema(schema: &Value, root: &str, secrets: bool) -> Result<(), String> {
    let size = serde_json::to_vec(schema).map_or(usize::MAX, |b| b.len());
    if size > MAX_CONFIG_BYTES {
        return Err(format!("{root}: larger than {MAX_CONFIG_BYTES} bytes"));
    }
    if schema.get("type").and_then(Value::as_str) != Some("object") {
        return Err(format!("{root}: must have type 'object'"));
    }
    check_node(schema, root, 0, Place::Root, secrets)
}

/// Whether the field `schema` describes is secret.
pub fn is_secret(schema: &Value) -> bool {
    schema.get("format").and_then(Value::as_str) == Some(SECRET_FORMAT)
}

/// `pattern`, compiled with core's limits.
pub(crate) fn compile_pattern(pattern: &str) -> Result<Regex, String> {
    if pattern.len() > MAX_PATTERN {
        return Err(format!("pattern is longer than {MAX_PATTERN} bytes"));
    }
    RegexBuilder::new(pattern)
        .size_limit(PATTERN_SIZE_LIMIT)
        .build()
        .map_err(|e| format!("pattern doesn't compile: {}", last_line(&e.to_string())))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Root,
    Nested,
    /// Below some `items`: no secret there, since one array value can't be stripped by name.
    InItems,
}

fn check_node(
    node: &Value,
    path: &str,
    depth: usize,
    place: Place,
    secrets: bool,
) -> Result<(), String> {
    let fail = |reason: String| Err(format!("{path}: {reason}"));
    if depth > MAX_DEPTH {
        return fail(format!("nested deeper than {MAX_DEPTH}"));
    }
    let typed = schema_type(node);
    let Some(node) = node.as_object() else {
        return fail("a schema must be an object".into());
    };
    // Keywords check against the non-null type, so `["integer", "null"]` takes `minimum`.
    let kind = match (node.get("type"), typed) {
        (None, _) => None,
        (Some(_), Some((t, false))) if TYPES.contains(&t) => Some(t),
        (Some(_), Some((t, true))) if NULLABLE.contains(&t) => Some(t),
        (Some(other), _) => return fail(format!("unsupported type {other}")),
    };
    let only_on = |keyword: &str, types: &[&str]| -> Result<(), String> {
        if kind.is_some_and(|k| types.contains(&k)) {
            return Ok(());
        }
        Err(format!(
            "{path}: '{keyword}' needs type {}",
            types.join(" or ")
        ))
    };

    for (keyword, value) in node {
        match keyword.as_str() {
            "$schema" if place == Place::Root && value.is_string() => {}
            "type" | "default" => {}
            "description" | "title" if value.is_string() => {}
            "properties" => {
                only_on(keyword, &["object"])?;
                let Some(properties) = value.as_object() else {
                    return fail("'properties' must be an object".into());
                };
                let inner = if place == Place::InItems {
                    Place::InItems
                } else {
                    Place::Nested
                };
                for (name, schema) in properties {
                    let path = format!("{path}/properties/{name}");
                    check_node(schema, &path, depth + 1, inner, secrets)?;
                }
            }
            "required" => {
                only_on(keyword, &["object"])?;
                check_required(node, value, path)?;
            }
            "enum" if value.as_array().is_some_and(|a| !a.is_empty()) => {}
            "minimum" | "maximum" if value.is_number() => only_on(keyword, &["number", "integer"])?,
            "minLength" | "maxLength" if value.is_u64() => only_on(keyword, &["string"])?,
            "pattern" => {
                only_on(keyword, &["string"])?;
                let Some(pattern) = value.as_str() else {
                    return fail("'pattern' must be a string".into());
                };
                if let Err(reason) = compile_pattern(pattern) {
                    return fail(reason);
                }
            }
            "items" => {
                only_on(keyword, &["array"])?;
                let items = format!("{path}/items");
                check_node(value, &items, depth + 1, Place::InItems, secrets)?;
            }
            "format" => {
                if !secrets && value.as_str() == Some(SECRET_FORMAT) {
                    return fail("a secret can't be a game setting".into());
                }
                if value.as_str() != Some(SECRET_FORMAT) {
                    return fail(format!("unsupported format {value}"));
                }
                only_on(keyword, &["string"])?;
                if place == Place::InItems {
                    return fail("a secret can't be inside 'items'".into());
                }
                if node.contains_key("default") {
                    return fail("a secret can't have a default".into());
                }
            }
            "$schema" | "description" | "title" | "enum" | "minimum" | "maximum" | "minLength"
            | "maxLength" => return fail(format!("invalid value for '{keyword}'")),
            other => return fail(format!("unsupported keyword '{other}'")),
        }
    }

    if let Some(default) = node.get("default") {
        let schema = Value::Object(node.clone());
        if let Some(problem) = problems(&schema, default).into_iter().next() {
            return fail(format!("default doesn't fit its schema ({problem})"));
        }
    }
    Ok(())
}

fn check_required(node: &Map<String, Value>, value: &Value, path: &str) -> Result<(), String> {
    let fail = |reason: String| Err(format!("{path}: {reason}"));
    let Some(names) = value.as_array() else {
        return fail("'required' must be an array".into());
    };
    let properties = node.get("properties").and_then(Value::as_object);
    let mut seen = Vec::new();
    for name in names {
        let Some(name) = name.as_str() else {
            return fail("'required' lists strings only".into());
        };
        if seen.contains(&name) {
            return fail(format!("'{name}' is required twice"));
        }
        seen.push(name);
        let Some(schema) = properties.and_then(|p| p.get(name)) else {
            return fail(format!("required '{name}' isn't one of its properties"));
        };
        if is_secret(schema) {
            return fail(format!("secret '{name}' can't be required"));
        }
    }
    Ok(())
}

/// regex puts the reason on its last line, below a picture of where it is.
fn last_line(text: &str) -> &str {
    let line = text.lines().map(str::trim).rfind(|l| !l.is_empty());
    let line = line.unwrap_or(text);
    line.strip_prefix("error: ").unwrap_or(line)
}

#[cfg(test)]
#[path = "config_schema_tests.rs"]
mod tests;
