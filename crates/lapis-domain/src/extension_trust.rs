//! What the player decided about extensions, and why a package didn't load.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Where an installed extension stands with the player, as of the last check.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ApprovalState {
    /// It only carries data, and its files are sound.
    NotRequired,
    /// This exact build may run once it is enabled.
    Approved,
    /// Sound and signed by a trusted publisher, but never approved.
    #[default]
    Needed,
    /// It is not the build that was approved.
    Changed,
    /// It can't be used, approved or not.
    Refused,
}

/// The GitHub release an extension was installed from, and how that release was chosen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseOrigin {
    /// `owner/repo`.
    pub repo: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_pattern: Option<String>,
    pub tag: String,
    /// The manifest version the release held.
    pub version: String,
    pub published_at: DateTime<Utc>,
}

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
