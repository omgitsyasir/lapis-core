//! The `remote` section of a manifest of kind `Remote` (`protocol/v1/lapis-sync.md` §6.1).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Dataset, check_config_schema};

/// The sidecar protocol version a `Remote` extension speaks.
pub const REMOTE_PROTOCOL: u32 = 1;
/// The most bytes one blob may have, and what `maxBlobBytes` defaults to: 256 MiB.
pub const MAX_REMOTE_BLOB_BYTES: u64 = 256 * 1024 * 1024;

/// Whether a remote encrypts before anything leaves the device (`lapis-sync.md` §6.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteEncryption {
    /// Nothing is promised.
    #[default]
    None,
    /// Every instance encrypts end to end, so private datasets may be pushed to it.
    EndToEnd,
    /// Each instance says in its `status` whether it encrypts; until its latest one says
    /// `endToEnd` it counts as `none`, and the opt-in for private datasets does not apply.
    PerInstance,
}

/// What a `Remote` extension carries and how its instances are configured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteManifest {
    /// Must be [`REMOTE_PROTOCOL`].
    pub protocol: u32,
    /// What one instance is configured with: a JSON Schema in core's config subset, where
    /// `format: "secret"` fields are kept in the keychain.
    pub instance_schema: Value,
    /// The datasets it can carry; absent for all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datasets: Option<Vec<Dataset>>,
    /// The most instances; absent for no limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_instances: Option<u32>,
    /// The largest blob it takes; absent for [`MAX_REMOTE_BLOB_BYTES`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_blob_bytes: Option<u64>,
    /// Whether instances encrypt before anything leaves the device; absent for `none`,
    /// `perInstance` when each instance reports it.
    #[serde(default)]
    pub encryption: RemoteEncryption,
}

impl RemoteManifest {
    /// `datasets`, or every selectable dataset when the manifest names none.
    pub fn datasets_or_all(&self) -> Vec<Dataset> {
        self.datasets
            .clone()
            .unwrap_or_else(|| Dataset::SELECTABLE.to_vec())
    }

    /// The largest blob that is sent to it, in bytes.
    pub fn blob_limit(&self) -> u64 {
        self.max_blob_bytes.unwrap_or(MAX_REMOTE_BLOB_BYTES)
    }

    /// Why this section can't be used, for people.
    pub(crate) fn problem(&self) -> Option<String> {
        if self.protocol != REMOTE_PROTOCOL {
            return Some(format!(
                "remote.protocol must be {REMOTE_PROTOCOL}, not {}",
                self.protocol
            ));
        }
        if let Err(reason) = check_config_schema(&self.instance_schema) {
            let reason = reason.replacen("configSchema", "remote/instanceSchema", 1);
            return Some(reason);
        }
        if let Some(datasets) = &self.datasets {
            if datasets.is_empty() {
                return Some("remote.datasets is empty".into());
            }
            if let Some(implicit) = datasets.iter().find(|d| !Dataset::SELECTABLE.contains(d)) {
                return Some(format!(
                    "remote.datasets can't list '{}'",
                    implicit.as_str()
                ));
            }
            let mut seen = HashSet::new();
            if let Some(repeat) = datasets.iter().find(|d| !seen.insert(**d)) {
                return Some(format!("remote.datasets lists '{}' twice", repeat.as_str()));
            }
        }
        if self.max_instances == Some(0) {
            return Some("remote.maxInstances must be at least 1".into());
        }
        if let Some(bytes) = self.max_blob_bytes
            && !(1..=MAX_REMOTE_BLOB_BYTES).contains(&bytes)
        {
            return Some(format!(
                "remote.maxBlobBytes must be 1 to {MAX_REMOTE_BLOB_BYTES}"
            ));
        }
        None
    }
}

#[cfg(test)]
#[path = "extension_remote_tests.rs"]
mod tests;
