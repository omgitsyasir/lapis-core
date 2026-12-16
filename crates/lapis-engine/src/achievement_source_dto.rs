//! What hosts see of achievement-file formats and of a dry run of one source rule.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// One built-in achievement file parser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementFormatDto {
    /// What a rule names in `format`.
    pub id: String,
    pub display_name: String,
    /// Where the layout usually lives, as source patterns.
    pub default_paths: Vec<String>,
}

/// What a source rule would read now. Nothing is recorded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementSourceTest {
    pub matched_files: Vec<PathBuf>,
    /// Achievements named in the readable files, locked ones included.
    pub parsed: u32,
    /// Of those, the unlocked ones.
    pub unlocked: u32,
    /// The first file that could not be read or parsed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<SourceTestError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceTestError {
    /// `achievements.sourceUnreadable`.
    pub code: String,
    /// The path and the reason.
    pub message: String,
}
