use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{ArtworkImage, CanonicalId};

/// One piece of downloadable content of a game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DlcEntry {
    /// What [`crate::LaunchAction::requires_dlc`] names.
    pub canonical_id: Option<CanonicalId>,
    pub name: String,
    pub description: Option<String>,
    pub owned: bool,
    pub installed: bool,
    pub size_bytes: Option<u64>,
    pub released_on: Option<DateTime<Utc>>,
    pub header: Option<ArtworkImage>,
}
