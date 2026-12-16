//! The result of a static, offline probe of a game folder. Pure data; the scanning lives in
//! `lapis-fs` and the orchestration in `lapis-engine`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{AchievementSource, ConfigPathRule, RuleSuggestion, SavePathRule};

/// What a probe found in one game folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameProbe {
    /// Likely launch executables, best first.
    pub exe_candidates: Vec<ExeCandidate>,
    /// Steamworks use, when a `steam_api` library sits in the folder.
    pub steamworks: Option<SteamworksInfo>,
    /// Anti-cheat products found (advisory).
    pub anti_cheat: Vec<String>,
    /// Third-party launchers and storefront runtimes found (advisory).
    pub launchers: Vec<String>,
    /// Whether a storefront emulator would be applied to this game.
    pub will_use_emu: bool,
    /// When the probe ran.
    pub probed_at: Option<DateTime<Utc>>,
    /// Save path rules worth adding, each as `set_save_paths` takes it.
    pub suggested_save_paths: Vec<RuleSuggestion<SavePathRule>>,
    /// Achievement sources worth adding, each as `set_achievement_sources` takes it.
    pub suggested_achievement_sources: Vec<RuleSuggestion<AchievementSource>>,
    /// Config path rules worth adding, each as `set_config_paths` takes it.
    pub suggested_config_paths: Vec<RuleSuggestion<ConfigPathRule>>,
    /// Error codes of suggestion providers that could not answer (e.g. `wiki.unavailable`).
    pub suggestion_warnings: Vec<String>,
}

/// One executable the probe considers launchable.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExeCandidate {
    /// Relative to the probed root, `/`-separated.
    pub path: String,
    pub score: i32,
    /// Stable reason codes with their contribution, e.g. `unity-data +40`.
    pub reasons: Vec<String>,
    pub product_name: Option<String>,
    pub file_version: Option<String>,
    pub size_bytes: u64,
}

/// What the Steamworks library and its consumers reveal.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteamworksInfo {
    /// Relative path of the `steam_api` library.
    pub dll: String,
    pub dll_version: Option<String>,
    /// `"1.57"`, `">=1.53"` or `"1.46-1.52"`; `None` when unknown.
    pub sdk_version: Option<String>,
    /// Sorted, deduplicated interface names such as `SteamUser023`.
    pub interfaces: Vec<String>,
    pub features: SteamFeatures,
    pub feature_source: FeatureSource,
    /// Every `steam_api` library found (`dll` among them): relative, `/`-separated,
    /// shallowest first (`steam_api64.dll` first on equal depth), at most 16. Older stored
    /// probes have none and read as empty.
    pub libraries: Vec<String>,
}

/// Steam features the game appears to use.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteamFeatures {
    pub achievements: bool,
    pub cloud: bool,
    pub rich_presence: bool,
    pub multiplayer: bool,
}

/// Where the feature flags were read from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FeatureSource {
    /// The game's own binaries.
    #[default]
    Game,
    /// The `steam_api` library, which lists every interface it supports.
    Dll,
}

#[cfg(test)]
#[path = "probe_tests.rs"]
mod tests;
