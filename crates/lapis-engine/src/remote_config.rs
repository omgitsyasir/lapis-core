//! What a person may give an instance: its config (checked against the extension's
//! `instanceSchema`), its name and its datasets.

use lapis_domain::{Dataset, SecretChange, split_secrets, validate_config, without_secrets};
use serde_json::Value;

/// The longest name, in bytes.
const MAX_NAME: usize = 128;

/// Checks `config` against `schema`. On success: the config without its secrets, as it is
/// stored, and the changes to the keychain (a string sets, `null` clears, absent keeps). On
/// failure: the JSON pointers of the fields that failed (`/` for a config that is no object).
pub(crate) fn check_instance(
    schema: &Value,
    config: &Value,
) -> Result<(Value, Vec<SecretChange>), Vec<String>> {
    if !config.is_object() {
        return Err(vec!["/".to_owned()]);
    }
    let (checked, changes) = split_secrets(schema, config);
    let problems = validate_config(schema, &checked);
    if !problems.is_empty() {
        // Each problem reads `pointer: message`.
        let mut paths: Vec<String> = problems
            .iter()
            .map(|p| {
                p.split_once(": ")
                    .map_or(p.as_str(), |(path, _)| path)
                    .to_owned()
            })
            .collect();
        paths.dedup();
        return Err(paths);
    }
    Ok((without_secrets(schema, &checked), changes))
}

/// The name an instance gets: `given` trimmed, or the extension's display name cut to fit.
/// Fails with the reason when `given` is empty, over 128 bytes or has a control character.
pub(crate) fn check_name(given: Option<&str>, default: &str) -> Result<String, String> {
    let Some(given) = given else {
        let mut name = default.trim().to_owned();
        while name.len() > MAX_NAME {
            name.pop();
        }
        return Ok(if name.is_empty() {
            "Remote".to_owned()
        } else {
            name
        });
    };
    let name = given.trim();
    if name.is_empty() || name.len() > MAX_NAME {
        return Err(format!("a name has 1 to {MAX_NAME} bytes"));
    }
    if name.chars().any(char::is_control) {
        return Err("a name has no control characters".to_owned());
    }
    Ok(name.to_owned())
}

/// `wanted` as a list in [`Dataset::SELECTABLE`] order without repeats. Fails when it is empty or
/// names a dataset the extension (`allowed`) does not carry.
pub(crate) fn check_datasets(
    wanted: &[Dataset],
    allowed: &[Dataset],
) -> Result<Vec<Dataset>, String> {
    if wanted.is_empty() {
        return Err("an instance carries at least one dataset".to_owned());
    }
    if let Some(implicit) = wanted.iter().find(|d| !Dataset::SELECTABLE.contains(d)) {
        let why = format!(
            "{} is carried by the engine's rules, not chosen",
            implicit.as_str()
        );
        return Err(why);
    }
    if let Some(unknown) = wanted.iter().find(|d| !allowed.contains(d)) {
        return Err(format!("the extension does not carry {}", unknown.as_str()));
    }
    Ok(Dataset::SELECTABLE
        .iter()
        .copied()
        .filter(|d| wanted.contains(d))
        .collect())
}

#[cfg(test)]
#[path = "remote_config_tests.rs"]
mod tests;
