//! What the engine tells a game unasked. `suspended` and `resumed` carry
//! [`EmptyParams`](crate::EmptyParams).

use serde::{Deserialize, Serialize};

/// `achievementUnlocked`: the first unlock of an achievement, however it was reported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementUnlockedNotice {
    pub api_name: String,
    /// RFC 3339.
    pub unlocked_at: String,
    #[serde(flatten)]
    pub details: AchievementDetails,
}

/// What is stored about an unlocked achievement; each part is sent only when known.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementDetails {
    /// At most 256 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// At most 1024 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// `Common`, `Uncommon`, `Rare` or `UltraRare`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rarity: Option<String>,
    /// An absolute path to a local image, at most 4096 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_path: Option<String>,
}
