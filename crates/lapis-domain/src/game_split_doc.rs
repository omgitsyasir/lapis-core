//! The split of [`crate::GameEntity`] on a stored JSON document (what a migration has), and
//! the key lists that say which part holds what.

use serde_json::{Map, Value};

/// The camelCase JSON keys of [`DeviceInstall`] other than `dlc`.
pub const INSTALL_KEYS: &[&str] = &[
    "state",
    "stateDetail",
    "installDir",
    "installOrigin",
    "installSizeBytes",
    "treeHash",
    "version",
    "availableVersion",
    "versionCheck",
    "scripts",
    "overlay",
    "probe",
    "processor",
    "suggestedSavePaths",
    "suggestedConfigPaths",
];

/// The keys of one `dlc` element that belong to the install part.
pub const DLC_INSTALL_KEYS: &[&str] = &["installed", "activeOverride"];

/// Entity keys that are computed, never stored in either part.
pub const DERIVED_KEYS: &[&str] = &["capabilities", "effective", "playtime", "sync", "aliases"];

/// The key of a `dlc` element that is computed (from the install flags).
pub const DLC_DERIVED_KEYS: &[&str] = &["active"];

/// [`GameEntity::split`] on a stored JSON document: install keys move to the second map, each
/// `dlc` element's install flags become the same-position element of the install `dlc`,
/// derived keys are dropped, and every other key (unknown ones too) stays in the first map.
pub fn split_document(mut doc: Map<String, Value>) -> (Map<String, Value>, Map<String, Value>) {
    let mut install = Map::new();
    for key in INSTALL_KEYS {
        if let Some(value) = doc.remove(*key) {
            install.insert((*key).to_owned(), value);
        }
    }
    for key in DERIVED_KEYS {
        doc.remove(*key);
    }
    if let Some(Value::Array(entries)) = doc.get_mut("dlc") {
        let mut flags = Vec::with_capacity(entries.len());
        for entry in entries.iter_mut() {
            flags.push(Value::Object(split_dlc(entry)));
        }
        install.insert("dlc".to_owned(), Value::Array(flags));
    }
    (doc, install)
}

/// Takes the install flags (and the match keys, copied) out of one `dlc` element.
fn split_dlc(entry: &mut Value) -> Map<String, Value> {
    let mut flags = Map::new();
    let Value::Object(fields) = entry else {
        return flags;
    };
    for key in ["canonicalId", "name"] {
        if let Some(value) = fields.get(key) {
            flags.insert(key.to_owned(), value.clone());
        }
    }
    for key in DLC_INSTALL_KEYS {
        if let Some(value) = fields.remove(*key) {
            flags.insert((*key).to_owned(), value);
        }
    }
    for key in DLC_DERIVED_KEYS {
        fields.remove(*key);
    }
    flags
}
