//! Where a game writes its own achievement files, so the engine can read unlocks from them.

use serde::{Deserialize, Serialize};

/// One file pattern and the layout of the files it names.
///
/// `path` uses the save-path variables (`{InstallDir}`, `%APPDATA%`, ...) and may hold `*` and
/// `?` within a segment. `format` is a parser id (`gse`, `codex`, ...); it is a plain string so
/// that an unknown id reaches the engine and is refused there with a typed code.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementSource {
    pub path: String,
    pub format: String,
}

#[cfg(test)]
#[path = "achievement_source_tests.rs"]
mod tests;
