//! Run attributes: opaque string key/values a host or a game sets on a live run. The core
//! never interprets them, except that [`PRIVATE_ATTRIBUTE`] has a meaning hosts agree on.
//! Pure rules only; storage and events live in `lapis-launch` and `lapis-engine`.

use std::collections::BTreeMap;

/// The attributes of one run, by key.
pub type RunAttributes = BTreeMap<String, String>;

/// The most attributes one run may hold.
pub const MAX_RUN_ATTRIBUTES: usize = 32;
/// The longest attribute key, in bytes.
pub const MAX_RUN_ATTRIBUTE_KEY: usize = 64;
/// The longest attribute value, in bytes.
pub const MAX_RUN_ATTRIBUTE_VALUE: usize = 256;
/// The well-known key a host sets to mark a run private; only the exact value `"true"` counts.
pub const PRIVATE_ATTRIBUTE: &str = "private";

/// Whether `key` matches `^[a-z][A-Za-z0-9.]{0,63}$`.
pub fn is_run_attribute_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    bytes.len() <= MAX_RUN_ATTRIBUTE_KEY
        && bytes.first().is_some_and(u8::is_ascii_lowercase)
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'.')
}

/// Whether the run is private: `private` is present and exactly `"true"`.
pub fn is_private(attributes: &RunAttributes) -> bool {
    attributes.get(PRIVATE_ATTRIBUTE).map(String::as_str) == Some("true")
}

/// What is wrong with one attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunAttributeFault {
    /// The key breaks the key pattern.
    Key,
    /// The value is over [`MAX_RUN_ATTRIBUTE_VALUE`] bytes.
    ValueTooLong,
    /// The run would hold more than [`MAX_RUN_ATTRIBUTES`] attributes; names a key being added.
    TooMany,
}

/// The attributes a call may not apply. The message never contains a key or a value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{} run attribute(s) are invalid", problems.len())]
pub struct InvalidRunAttributes {
    /// The key of each fault and what is wrong with it, in key order.
    pub problems: Vec<(String, RunAttributeFault)>,
}

impl InvalidRunAttributes {
    /// One JSON Pointer (RFC 6901) per problem: `prefix`, `/`, the escaped key.
    pub fn paths(&self, prefix: &str) -> Vec<String> {
        self.problems
            .iter()
            .map(|(key, _)| format!("{prefix}/{}", key.replace('~', "~0").replace('/', "~1")))
            .collect()
    }
}

fn fault_of(key: &str, value: Option<&str>) -> Option<RunAttributeFault> {
    if !is_run_attribute_key(key) {
        return Some(RunAttributeFault::Key);
    }
    value
        .filter(|v| v.len() > MAX_RUN_ATTRIBUTE_VALUE)
        .map(|_| RunAttributeFault::ValueTooLong)
}

/// Checks the attributes a run is launched with.
pub fn check_run_attributes(attributes: &RunAttributes) -> Result<(), InvalidRunAttributes> {
    let mut problems: Vec<_> = attributes
        .iter()
        .filter_map(|(k, v)| fault_of(k, Some(v)).map(|f| (k.clone(), f)))
        .collect();
    if problems.is_empty() && attributes.len() > MAX_RUN_ATTRIBUTES {
        problems = attributes
            .keys()
            .map(|k| (k.clone(), RunAttributeFault::TooMany))
            .collect();
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(InvalidRunAttributes { problems })
    }
}

/// Applies `changes` (`None` removes a key) to `current`. Returns the new map, or `None`
/// when nothing changes (removing an absent key, setting the value a key already has).
/// All or nothing: any invalid change refuses the whole call.
pub fn apply_run_attribute_changes(
    current: &RunAttributes,
    changes: &BTreeMap<String, Option<String>>,
) -> Result<Option<RunAttributes>, InvalidRunAttributes> {
    let mut problems: Vec<_> = changes
        .iter()
        .filter_map(|(k, v)| fault_of(k, v.as_deref()).map(|f| (k.clone(), f)))
        .collect();
    if !problems.is_empty() {
        return Err(InvalidRunAttributes { problems });
    }
    let mut next = current.clone();
    for (key, value) in changes {
        match value {
            Some(value) => next.insert(key.clone(), value.clone()),
            None => next.remove(key),
        };
    }
    if next.len() > MAX_RUN_ATTRIBUTES {
        problems = changes
            .iter()
            .filter(|(k, v)| v.is_some() && !current.contains_key(*k))
            .map(|(k, _)| (k.clone(), RunAttributeFault::TooMany))
            .collect();
        return Err(InvalidRunAttributes { problems });
    }
    Ok((next != *current).then_some(next))
}

#[cfg(test)]
#[path = "run_attributes_tests.rs"]
mod tests;
