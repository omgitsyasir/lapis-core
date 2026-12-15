//! Where an installed extension came from, and why a package didn't load.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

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
