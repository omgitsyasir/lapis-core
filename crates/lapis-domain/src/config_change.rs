//! Checking a change to a config or to a game's settings: only what the caller changes is
//! held to the local schema, so a value merged from a newer version can be sent back as is.

use serde_json::{Map, Value};

use crate::config_schema::MAX_CONFIG_BYTES;
use crate::config_value::{ConfigProblem, escape, problems_at};
use crate::setting_key;

/// What is wrong with `new` as an extension's config, given the `stored` one. As with
/// [`validate_config`](crate::validate_config), but problems under a top-level key that is in
/// both and equal are dropped; a missing root `required` key or a root that isn't an object
/// is still reported.
pub fn config_change_problems(schema: &Value, stored: &Value, new: &Value) -> Vec<ConfigProblem> {
    if too_large(new) {
        return vec![too_large_problem()];
    }
    let unchanged = |path: &str| {
        let key = first_key(path);
        match (key, stored.as_object(), new.as_object()) {
            (Some(key), Some(old), Some(now)) => {
                matches!((old.get(&key), now.get(&key)), (Some(a), Some(b)) if a == b)
            }
            _ => false,
        }
    };
    problems_at(schema, new, "")
        .into_iter()
        .filter(|problem| !unchanged(&problem.path))
        .collect()
}

/// What is wrong with the `submitted` settings of a game for an extension whose
/// `gameSettingsSchema` is `schema`: only keys that differ from `stored` are checked, each
/// must be a property of the schema and fit it. The root `required` is not enforced, since
/// `{}` (inherit everything) is always valid.
pub fn game_settings_problems(
    schema: &Value,
    stored: &Map<String, Value>,
    submitted: &Map<String, Value>,
) -> Vec<ConfigProblem> {
    if too_large(&Value::Object(submitted.clone())) {
        return vec![too_large_problem()];
    }
    let properties = schema.get("properties").and_then(Value::as_object);
    let mut found = Vec::new();
    for (key, value) in submitted {
        if stored.get(key) == Some(value) {
            continue;
        }
        let path = format!("/{}", escape(key));
        if key.is_empty() {
            found.push(problem("/", "invalid key"));
        } else if let Some(property) = properties.and_then(|p| p.get(key)) {
            found.extend(problems_at(property, value, &path));
        } else {
            found.push(problem(&path, "is not a game setting"));
        }
    }
    found
}

fn problem(path: &str, reason: &str) -> ConfigProblem {
    ConfigProblem {
        path: path.to_owned(),
        reason: reason.to_owned(),
    }
}

fn too_large(value: &Value) -> bool {
    serde_json::to_vec(value).map_or(usize::MAX, |b| b.len()) > MAX_CONFIG_BYTES
}

fn too_large_problem() -> ConfigProblem {
    problem("/", &format!("larger than {MAX_CONFIG_BYTES} bytes"))
}

/// The top-level key a problem path starts with; `None` for the root.
fn first_key(path: &str) -> Option<String> {
    let rest = path.strip_prefix('/')?;
    let token = rest.split('/').next().unwrap_or_default();
    (!token.is_empty()).then(|| setting_key(&format!("/{token}")))?
}

#[cfg(test)]
#[path = "config_change_tests.rs"]
mod tests;
