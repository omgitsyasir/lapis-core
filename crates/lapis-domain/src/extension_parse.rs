//! Reading `lapis-extension.json` bytes, with the kinds only schema version 1 had refused
//! by name.

use crate::{CoreError, ExtensionManifest};

/// Kinds a version 1 manifest could name that nothing runs any more.
const REMOVED_KINDS: &[&str] = &["Discover", "ManifestSource", "Preset", "SaveSync"];

impl ExtensionManifest {
    /// Parses a manifest. A removed kind gives [`CoreError::UnsupportedKind`]; anything else
    /// that doesn't parse gives [`CoreError::InvalidManifest`]. Shape is checked by `validate`.
    pub fn from_json(bytes: &[u8]) -> Result<Self, CoreError> {
        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|e| CoreError::InvalidManifest(e.to_string()))?;
        if let Some(kind) = value.get("kind").and_then(serde_json::Value::as_str)
            && REMOVED_KINDS.contains(&kind)
        {
            return Err(CoreError::UnsupportedKind(kind.to_owned()));
        }
        serde_json::from_value(value).map_err(|e| CoreError::InvalidManifest(e.to_string()))
    }
}

#[cfg(test)]
#[path = "extension_parse_tests.rs"]
mod tests;
