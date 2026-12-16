//! The `prepare` call of an overlay pack on the wire: what the host sends and what it reads
//! back. See `protocol/v1/lapis-extension-sidecar.md`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Utc};
use lapis_domain::{CanonicalId, StoreIdentity};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::wire::{PROTOCOL_VERSION, request_line};

/// How long a `prepare` may take, from the start to the end of its process tree.
pub const PREPARE_TIMEOUT: Duration = Duration::from_secs(30);
/// The longest stdout line of a `prepare`, without its newline.
pub(crate) const MAX_PREPARE_LINE: usize = 1024 * 1024;

/// What a pack's `prepare` is told about the game it prepares. Sidecars ignore members they
/// don't know, so more may be added without a protocol bump.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareRequest {
    pub game_id: String,
    pub canonical_id: CanonicalId,
    pub title: String,
    /// Absolute. The sidecar never writes into it.
    pub install_dir: PathBuf,
    /// Absolute and empty: where the sidecar writes.
    pub staging_dir: PathBuf,
    /// Relative, `/`-separated folders of the replaced files; `""` is the install folder.
    pub target_dirs: Vec<String>,
    /// The game's metadata, as the engine's DTO writes it.
    pub metadata: Value,
    pub achievements: Vec<PrepareAchievement>,
    /// Empty until a provider supplies definitions.
    pub stats: Vec<PrepareStat>,
    pub dlc: Vec<PrepareDlc>,
    /// The host's UI language, a BCP 47 tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// The player on the store of the canonical id's namespace, as the host set it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store_identity: Option<StoreIdentity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareAchievement {
    pub api_name: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub hidden: bool,
    /// Absolute path of the stored icon file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlocked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareStat {
    pub api_name: String,
    /// `int`, `float` or `avgrate`.
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareDlc {
    pub canonical_id: CanonicalId,
    /// The key of `canonical_id`, when it is on the game's own store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub owned: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PrepareParams<'a> {
    protocol_version: u32,
    data_dir: &'a Path,
    #[serde(flatten)]
    request: &'a PrepareRequest,
}

/// The request's line, newline included. Fails on a path that is not UTF-8.
pub(crate) fn prepare_line(
    request: &PrepareRequest,
    data_dir: &Path,
) -> Result<Vec<u8>, serde_json::Error> {
    let params = PrepareParams {
        protocol_version: PROTOCOL_VERSION,
        data_dir,
        request,
    };
    request_line("prepare", &params)
}

#[derive(Deserialize)]
struct Prepared {
    files: Vec<String>,
}

/// Reads the result of a `prepare`: the staged files, relative to `stagingDir`. Members it
/// doesn't know are ignored; the paths are checked later.
pub(crate) fn prepared_files(result: Value) -> Result<Vec<String>, String> {
    serde_json::from_value::<Prepared>(result)
        .map(|prepared| prepared.files)
        .map_err(|e| format!("a prepare result is not {{\"files\": [string]}}: {e}"))
}

#[cfg(test)]
#[path = "prepare_tests.rs"]
mod tests;
