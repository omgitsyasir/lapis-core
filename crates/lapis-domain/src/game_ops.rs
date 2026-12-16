//! A game record as op fields: which JSON pointers an edit turns into ops
//! (`protocol/v1/lapis-sync.md` §1, §3.1).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::OpChange;

/// The record keys that are synced as one field each. `id` and `configProfiles` are not.
pub const GAME_RECORD_FIELDS: &[&str] = &[
    "canonicalId",
    "title",
    "dlc",
    "sources",
    "metadata",
    "artwork",
    "actions",
    "roms",
    "savePaths",
    "achievementSources",
    "configPaths",
];

/// Image keys that name a device's cache, never synced.
const DEVICE_CACHE_KEYS: &[&str] = &["localPath", "thumbPath"];

/// The fields of a record document: `/<key>` for each synced key present, and `/user/<key>`
/// for each key of `user`. Cache paths are removed from `/artwork` and `/dlc`.
pub fn game_fields(record_doc: &Value) -> BTreeMap<String, Value> {
    let mut fields = BTreeMap::new();
    let Some(doc) = record_doc.as_object() else {
        return fields;
    };
    for key in GAME_RECORD_FIELDS {
        if let Some(value) = doc.get(*key) {
            let mut value = value.clone();
            if matches!(*key, "artwork" | "dlc") {
                strip_cache_paths(&mut value);
            }
            fields.insert(format!("/{key}"), value);
        }
    }
    if let Some(Value::Object(user)) = doc.get("user") {
        for (key, value) in user {
            fields.insert(format!("/user/{key}"), value.clone());
        }
    }
    fields
}

/// Removes every `localPath` and `thumbPath` key, at any depth.
pub fn strip_cache_paths(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.retain(|key, _| !DEVICE_CACHE_KEYS.contains(&key.as_str()));
            map.values_mut().for_each(strip_cache_paths);
        }
        Value::Array(items) => items.iter_mut().for_each(strip_cache_paths),
        _ => {}
    }
}

/// What turns `old` into `new`, sorted by pointer: a set for each changed or added field and a
/// tombstone for each removed one. `None` for `old` sets every field.
pub fn diff_fields(
    old: Option<&BTreeMap<String, Value>>,
    new: &BTreeMap<String, Value>,
) -> Vec<(String, OpChange)> {
    let Some(old) = old else {
        return new
            .iter()
            .map(|(field, value)| (field.clone(), OpChange::Set(value.clone())))
            .collect();
    };
    let mut changes: Vec<(String, OpChange)> = new
        .iter()
        .filter(|(field, value)| old.get(*field) != Some(*value))
        .map(|(field, value)| (field.clone(), OpChange::Set(value.clone())))
        .collect();
    changes.extend(
        old.keys()
            .filter(|field| !new.contains_key(*field))
            .map(|field| (field.clone(), OpChange::Tombstone)),
    );
    changes.sort_by(|a, b| a.0.cmp(&b.0));
    changes
}

#[cfg(test)]
#[path = "game_ops_tests.rs"]
mod tests;
