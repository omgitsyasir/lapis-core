use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Which build of a game is meant, as its store names it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameVersion {
    pub build_id: Option<String>,
    /// `None` is the store's default branch.
    pub branch: Option<String>,
    /// What people call it, like `1.4.2`.
    pub label: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}
