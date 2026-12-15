//! Where an extension's secrets sit in its config: the JSON pointers of every
//! `format: "secret"` property, and splitting a new config into its secrets and the rest.
//!
//! The schema must have passed [`check_config_schema`](crate::check_config_schema), which
//! keeps secrets out of `items`, so every secret is reached through `properties` alone.

use serde_json::{Map, Value};

use crate::config_schema::is_secret;

/// A secret's change in a new config: `Some` sets it, `None` (a JSON `null`) clears it.
pub type SecretChange = (String, Option<String>);

/// The RFC 6901 JSON pointer of every secret property, at any depth under `properties`
/// (never under `items`), like `/webApiKey` or `/account/token`; `~` and `/` in names are
/// escaped as `~0` and `~1`. In schema order.
pub fn secret_pointers(schema: &Value) -> Vec<String> {
    let mut found = Vec::new();
    collect(schema, "", &mut found);
    found
}

/// The secrets `value` sets or clears, and a copy of `value` to check against the schema.
/// A string secret is `(pointer, Some(text))` and stays in the copy, so its `minLength` or
/// `pattern` is checked; a `null` one is `(pointer, None)` and is removed from the copy. A
/// secret that is absent (also when the object holding it is) is not listed and stays as it
/// is. Any other value is left in the copy for the schema check to refuse. Store the copy
/// only through [`without_secrets`](crate::without_secrets).
pub fn split_secrets(schema: &Value, value: &Value) -> (Value, Vec<SecretChange>) {
    let mut copy = value.clone();
    let mut changes = Vec::new();
    split(schema, &mut copy, "", &mut changes);
    (copy, changes)
}

fn collect(schema: &Value, path: &str, found: &mut Vec<String>) {
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return;
    };
    for (name, sub) in properties {
        let pointer = format!("{path}/{}", escape(name));
        if is_secret(sub) {
            found.push(pointer);
        } else {
            collect(sub, &pointer, found);
        }
    }
}

fn split(schema: &Value, value: &mut Value, path: &str, changes: &mut Vec<SecretChange>) {
    let properties = schema.get("properties").and_then(Value::as_object);
    let (Some(properties), Some(object)) = (properties, value.as_object_mut()) else {
        return;
    };
    for (name, sub) in properties {
        let pointer = format!("{path}/{}", escape(name));
        if is_secret(sub) {
            take(object, name, pointer, changes);
        } else if let Some(inner) = object.get_mut(name) {
            split(sub, inner, &pointer, changes);
        }
    }
}

fn take(
    object: &mut Map<String, Value>,
    name: &str,
    pointer: String,
    changes: &mut Vec<SecretChange>,
) {
    match object.get(name) {
        Some(Value::String(text)) => {
            changes.push((pointer, Some(text.clone())));
        }
        Some(Value::Null) => {
            changes.push((pointer, None));
            object.remove(name);
        }
        // Absent stays as it is; anything else is the schema check's to refuse.
        _ => {}
    }
}

fn escape(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}

#[cfg(test)]
#[path = "config_secrets_tests.rs"]
mod tests;
