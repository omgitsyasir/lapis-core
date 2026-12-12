//! What the player decided about extensions, and why a package didn't load.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The player let one exact build of an executable extension run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionApproval {
    pub id: String,
    pub version: String,
    /// BLAKE3 hex of the signed bytes that were approved.
    pub digest: String,
    pub publisher_key: String,
    pub approved_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedPublisher {
    /// Base64 ed25519 public key.
    pub key: String,
    pub name: String,
    pub added_at: DateTime<Utc>,
}

/// Why a package folder is not usable right now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionLoadError {
    pub folder: String,
    /// Absent when the package couldn't be read far enough to know it.
    pub extension_id: Option<String>,
    pub message: String,
    pub recorded_at: DateTime<Utc>,
}
