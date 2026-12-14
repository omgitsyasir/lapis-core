use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{ArtworkImage, CanonicalId};

/// One piece of downloadable content of a game.
///
/// `installed` comes from providers or `set_dlc` only: core reads no DLC list from
/// emulator or overlay config.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DlcEntry {
    /// What [`crate::LaunchAction::requires_dlc`] names.
    pub canonical_id: Option<CanonicalId>,
    pub name: String,
    pub description: Option<String>,
    pub owned: bool,
    pub installed: bool,
    /// The player's choice; `None` follows `installed`.
    pub active_override: Option<bool>,
    /// Derived: `active_override` or else `installed`. Never authoritative.
    pub active: bool,
    pub size_bytes: Option<u64>,
    pub released_on: Option<DateTime<Utc>>,
    pub header: Option<ArtworkImage>,
}

impl DlcEntry {
    /// Whether the content is switched on: the override, else whether it is installed.
    pub fn effective_active(&self) -> bool {
        self.active_override.unwrap_or(self.installed)
    }
}
