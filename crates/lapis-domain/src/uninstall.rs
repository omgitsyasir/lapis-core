//! What an uninstall is asked to remove, what it would remove and what it did.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{GameState, PrefixTarget};

/// Which of a game's things go. Everything is off by default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UninstallOptions {
    /// The install folder.
    pub files: bool,
    /// The save files outside shared folders.
    pub saves: bool,
    pub config_profiles: bool,
    /// The game's cache paths and `extra_cache_dirs`.
    pub caches: bool,
    /// The stored save history.
    pub snapshots: bool,
    pub media: bool,
    pub remove_record: bool,
    /// Lets files be deleted in a folder the player added by hand.
    pub allow_adopted: bool,
    /// Absolute folders that go with `caches`.
    pub extra_cache_dirs: Vec<PathBuf>,
    /// Where a Wine or Proton game's saves and caches are.
    pub prefix: Option<PrefixTarget>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UninstallCategory {
    Files,
    Saves,
    ConfigProfiles,
    Caches,
    Snapshots,
    Media,
}

/// One thing that is deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallItem {
    pub category: UninstallCategory,
    pub path: PathBuf,
    /// The whole tree below `path` goes.
    pub folder: bool,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeptReason {
    /// In a folder other things are in too.
    SharedFolder,
    Link,
    /// A path rule that names no folder on this device.
    UnresolvedRule,
    Missing,
    /// Written after the uninstall was planned.
    Changed,
}

/// Something that was asked for and stays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptItem {
    pub category: UninstallCategory,
    /// A path, or the rule that names none.
    pub path: String,
    pub reason: KeptReason,
}

/// What an uninstall would do now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallPlan {
    pub game_id: Uuid,
    pub items: Vec<UninstallItem>,
    pub kept: Vec<KeptItem>,
    /// The saves are recorded in the save history first.
    pub safety_snapshot: bool,
    pub remove_record: bool,
    /// `None` when the record is removed.
    pub state_after: Option<GameState>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallReport {
    pub game_id: Uuid,
    pub removed: Vec<UninstallItem>,
    pub kept: Vec<KeptItem>,
    /// The save state recorded before anything was deleted.
    pub safety_save_id: Option<String>,
    pub record_removed: bool,
}

/// The setting holding the [`crate::SavePathRule`]s that name a game's caches.
pub fn cache_paths_key(game_id: Uuid) -> crate::SettingKey<Vec<crate::SavePathRule>> {
    crate::SettingKey::scoped(&crate::CACHE_PATHS_PREFIX, game_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_left_out_are_off() {
        let options: UninstallOptions = serde_json::from_str(r#"{"removeRecord":true}"#).unwrap();

        assert_eq!(
            options,
            UninstallOptions {
                remove_record: true,
                ..Default::default()
            }
        );
    }
}
