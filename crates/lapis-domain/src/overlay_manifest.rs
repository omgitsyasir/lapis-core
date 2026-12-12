//! `.lapis-vanilla/overlay-{provider}.json`: what an overlay wrote and what it replaced.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayManifest {
    /// Always [`OverlayManifest::SCHEMA`].
    pub schema: u32,
    pub provider: String,
    pub version: Option<String>,
    #[serde(alias = "appliedOn")]
    pub applied_at: DateTime<Utc>,
    pub files: Vec<OverlayFileRecord>,
}

impl OverlayManifest {
    pub const SCHEMA: u32 = 1;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayFileRecord {
    /// Relative to the install root, `/`-separated.
    pub path: String,
    /// An original existed and is kept under `.lapis-vanilla/files/`.
    pub replaced: bool,
    pub size: u64,
    pub blake3: String,
    pub original_size: Option<u64>,
    pub original_blake3: Option<String>,
}
