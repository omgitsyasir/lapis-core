//! What the version calls take and give back.

use lapis_domain::DepotRef;
use serde::{Deserialize, Serialize};

use crate::SaveChange;

/// The installed build as the player or a client states it. Validated on the way in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstalledVersionInput {
    pub build_id: String,
    /// Blank or `None` is the default branch.
    pub branch: Option<String>,
    pub label: Option<String>,
    pub depots: Vec<DepotRef>,
}

/// The saves, pinned before an update changes the install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreUpdateSnapshot {
    /// The save id of the saves as they are; `None` when there are none.
    pub save_id: Option<String>,
    pub change: SaveChange,
    pub reason: String,
}
