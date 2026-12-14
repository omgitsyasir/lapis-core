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

/// How the wiki page was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchedBy {
    SteamAppId,
    Title,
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

/// One path the wiki lists, translated and checked on this device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedRule {
    pub kind: SuggestedKind,
    pub os: Os,
    /// The wiki's own text.
    pub template: String,
    /// The portable rule, when the template translated.
    pub rule: Option<SavePathRule>,
    pub resolved_path: Option<PathBuf>,
    /// Whether `resolved_path` exists here.
    pub exists: bool,
    /// Why there is no usable path.
    pub skipped: Option<String>,
}

/// What the wiki says about where a game keeps its files. Never applied by itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSuggestions {
    pub source: Option<WikiSource>,
    pub rules: Vec<SuggestedRule>,
}
