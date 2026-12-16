//! What the probe and save-path suggestions hand to a host.

use std::path::PathBuf;

use lapis_domain::{Os, SavePathRule};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What to probe: a game of the library, or any folder (which touches no game).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProbeTarget {
    #[serde(rename = "gameId")]
    Game(Uuid),
    #[serde(rename = "path")]
    Path(PathBuf),
}

/// How the wiki page or the manifest entry was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchedBy {
    SteamAppId,
    Title,
    /// The canonical id's key, its namespace being one the host listed in
    /// `SaveManifestConfig::id_namespaces`.
    StoreId,
}

/// Which Ludusavi manifest entry the suggestions come from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestSource {
    pub title: String,
    pub matched_by: MatchedBy,
}

/// Where a suggested rule comes from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SuggestionProvider {
    #[default]
    Pcgamingwiki,
    Ludusavi,
}

/// Which wiki page the suggestions come from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WikiSource {
    pub page: String,
    pub matched_by: MatchedBy,
}

/// Whether a suggested path holds saves or configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SuggestedKind {
    Save,
    Config,
}

/// One path the wiki or the manifest lists, translated and checked on this device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedRule {
    pub kind: SuggestedKind,
    /// For a manifest path that names no OS, this device's.
    pub os: Os,
    /// The wiki's or the manifest's own text.
    pub template: String,
    /// The portable rule, when the template translated.
    pub rule: Option<SavePathRule>,
    pub resolved_path: Option<PathBuf>,
    /// Whether `resolved_path` exists here.
    pub exists: bool,
    /// Why there is no usable path.
    pub skipped: Option<String>,
    #[serde(default)]
    pub provider: SuggestionProvider,
}

/// What the wiki and the Ludusavi manifest say about where a game keeps its files: the
/// wiki's rules first. Never applied by itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSuggestions {
    pub source: Option<WikiSource>,
    #[serde(default)]
    pub manifest: Option<ManifestSource>,
    pub rules: Vec<SuggestedRule>,
}
