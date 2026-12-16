//! The `describe` method: what a metadata provider is asked about a game, and what it may
//! answer. Every member of the answer is untrusted and checked by the caller.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use lapis_domain::{
    ArtworkKind, CanonicalId, GameMetadata, GameVersion, LaunchAction, SavePathRule, StreamKind,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::wire::{PROTOCOL_VERSION, request_line, typed};
use crate::wire_lenient::soften;

/// The longest stdout line of a `describe`: a whole description is one line.
pub(crate) const MAX_DESCRIBE_LINE: usize = 8 * 1024 * 1024;

/// What to describe, and where image files go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescribeRequest {
    pub canonical_id: CanonicalId,
    pub title: String,
    /// BCP 47, like `en`.
    pub language: String,
    /// Absolute and existing.
    pub staging_dir: PathBuf,
}

/// What a provider knows about a game.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Description {
    pub metadata: Option<GameMetadata>,
    pub artwork: Vec<DescribedImage>,
    pub actions: Vec<LaunchAction>,
    pub save_paths: Vec<SavePathRule>,
    pub available_version: Option<GameVersion>,
    pub dlc: Vec<DescribedDlc>,
    pub achievements: Vec<DescribedAchievement>,
    pub logo: Option<DescribedMedia>,
    pub screenshots: Vec<DescribedScreenshot>,
    pub trailers: Vec<DescribedTrailer>,
    /// `[{rule, reason}]` save path rules to suggest, never applied. Raw, so that one bad
    /// item is dropped by the caller instead of refusing the description. `None` when the
    /// member was left out (which keeps what is stored); `[]` clears.
    pub save_path_hints: Option<Vec<Value>>,
    /// `[{rule, reason}]` config path rules to suggest, as `save_path_hints`.
    pub config_path_hints: Option<Vec<Value>>,
}

/// An image whose kind is implied by where it appears (logo, screenshot, poster).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DescribedMedia {
    /// `/`-separated, below the staging folder.
    pub file: Option<String>,
    pub remote_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DescribedScreenshot {
    pub full: DescribedMedia,
    #[serde(default)]
    pub thumb: Option<DescribedMedia>,
}

/// A trailer; streams are http(s) addresses and are never downloaded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DescribedTrailer {
    pub name: Option<String>,
    pub poster: Option<DescribedMedia>,
    pub webm: Option<String>,
    pub mp4: Option<String>,
    pub hls: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DescribedImage {
    pub kind: ArtworkKind,
    /// `/`-separated, below the staging folder.
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub thumb_file: Option<String>,
    #[serde(default)]
    pub remote_url: Option<String>,
    #[serde(default)]
    pub thumb_url: Option<String>,
    #[serde(default)]
    pub stream_url: Option<String>,
    #[serde(default)]
    pub stream_kind: Option<StreamKind>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
}

/// One DLC. Whether the player owns or has it is not the provider's to say.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DescribedDlc {
    pub canonical_id: Option<CanonicalId>,
    pub name: String,
    pub description: Option<String>,
    pub size_bytes: Option<u64>,
    pub released_on: Option<DateTime<Utc>>,
    pub header: Option<DescribedImage>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DescribedAchievement {
    pub api_name: String,
    pub name: String,
    pub description: Option<String>,
    /// `None` when the provider didn't say.
    pub hidden: Option<bool>,
    pub global_percent: Option<f32>,
    pub icon: Option<DescribedImage>,
    pub icon_locked: Option<DescribedImage>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DescribeParams<'a> {
    protocol_version: u32,
    capability: &'a str,
    canonical_id: &'a CanonicalId,
    title: &'a str,
    language: &'a str,
    staging_dir: &'a Path,
    data_dir: &'a Path,
}

/// The request's line, newline included. Fails on a path that is not UTF-8.
pub(crate) fn describe_line(
    capability: &str,
    request: &DescribeRequest,
    data_dir: &Path,
) -> Result<Vec<u8>, serde_json::Error> {
    let params = DescribeParams {
        protocol_version: PROTOCOL_VERSION,
        capability,
        canonical_id: &request.canonical_id,
        title: &request.title,
        language: &request.language,
        staging_dir: &request.staging_dir,
        data_dir,
    };
    request_line("describe", &params)
}

/// Reads the result of a `describe`.
pub(crate) fn description(mut result: Value) -> Result<Description, String> {
    if let Some(members) = result.as_object_mut() {
        soften(members, "availableVersion");
    } else {
        return Err("a result is not an object".into());
    }
    typed("result", result)
}

#[cfg(test)]
#[path = "describe_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "describe_media_tests.rs"]
mod media_tests;
