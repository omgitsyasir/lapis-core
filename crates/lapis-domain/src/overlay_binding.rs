//! Which overlay packs go on a game at launch. Kept in the settings table.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What every setting holding a game's [`OverlayBinding`]s starts with.
pub const OVERLAY_BINDINGS_PREFIX: &str = "overlay.bindings.";

/// The setting holding the bindings of `game_id`.
pub fn overlay_bindings_key(game_id: Uuid) -> String {
    format!("{OVERLAY_BINDINGS_PREFIX}{game_id}")
}

/// One overlay pack applied to a game for the length of each launch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlayBinding {
    pub extension_id: String,
    /// The player agreed to overlay a title with non-invasive protection.
    pub confirmed: bool,
    /// Files written along with the pack's, such as an emulator's settings.
    pub extra_files: Vec<OverlayTextFile>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlayTextFile {
    /// Relative to the game folder, `/`-separated.
    pub path: String,
    pub text: String,
}
