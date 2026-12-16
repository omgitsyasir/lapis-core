//! What a host passes to add a game, set its artwork, DLC and achievements, or report progress.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use lapis_domain::{
    ArtworkKind, CanonicalId, GameMetadata, LaunchAction, LogoPosition, RomEntry, SavePathRule,
    StreamKind,
};
use serde::{Deserialize, Serialize};

/// A game whose files are already on this computer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalGameDto {
    pub title: String,
    /// Absolute. Nothing in it is created or changed.
    pub install_dir: PathBuf,
    /// `None` makes a `local:` id.
    #[serde(default)]
    pub canonical_id: Option<CanonicalId>,
    #[serde(default)]
    pub actions: Vec<LaunchAction>,
    #[serde(default)]
    pub roms: Vec<RomEntry>,
    #[serde(default)]
    pub save_paths: Vec<SavePathRule>,
    #[serde(default)]
    pub metadata: GameMetadata,
}

/// One image or video of a game. Needs a `source`, `remote_url` or `stream_url`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtworkInput {
    pub kind: ArtworkKind,
    /// A file to copy into the media folder.
    #[serde(default)]
    pub source: Option<PathBuf>,
    /// A thumbnail image to copy.
    #[serde(default)]
    pub thumb_source: Option<PathBuf>,
    /// Kept as given; the engine downloads nothing.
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

/// The whole artwork of a game.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArtworkRequest {
    pub images: Vec<ArtworkInput>,
    pub logo_position: Option<LogoPosition>,
}

/// One DLC of a game: a [`lapis_domain::DlcEntry`] whose header is still to be copied.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DlcInput {
    pub canonical_id: Option<CanonicalId>,
    pub name: String,
    pub description: Option<String>,
    pub owned: bool,
    pub installed: bool,
    pub size_bytes: Option<u64>,
    pub released_on: Option<DateTime<Utc>>,
    /// Stored as a `Header` image, whatever `kind` it says.
    pub header: Option<ArtworkInput>,
}

/// One achievement: a [`lapis_domain::AchievementDefinition`] whose icons are still to be copied.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AchievementInput {
    pub api_name: String,
    pub name: String,
    pub description: Option<String>,
    pub hidden: bool,
    pub global_percent: Option<f32>,
    /// Stored as an `Icon` image, whatever `kind` it says.
    pub icon: Option<ArtworkInput>,
    pub icon_locked: Option<ArtworkInput>,
}

/// What the player has done towards one achievement.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementReport {
    pub api_name: String,
    #[serde(default)]
    pub unlocked_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub current: Option<u32>,
    #[serde(default)]
    pub max: Option<u32>,
    /// Where the unlock was read: `file:<format>` for achievement-file ingest. Not stored.
    #[serde(default)]
    pub source: Option<String>,
}
