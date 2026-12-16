//! The value of a `device` op (`protocol/v1/lapis-sync.md` §3.8): what a device calls itself.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The longest device name, in bytes.
pub const MAX_DEVICE_NAME_BYTES: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceValue {
    pub name: String,
    pub os: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sync_at: Option<DateTime<Utc>>,
    /// Members of a newer build, kept as received.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl DeviceValue {
    /// Whether the name and OS are usable.
    pub fn check(&self) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() || name.len() > MAX_DEVICE_NAME_BYTES {
            return Err(format!(
                "a device name is 1 to {MAX_DEVICE_NAME_BYTES} bytes"
            ));
        }
        if self.os.is_empty() {
            return Err("a device needs an os".to_owned());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "device_value_tests.rs"]
mod tests;
