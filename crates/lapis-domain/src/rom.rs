use serde::{Deserialize, Serialize};

/// One ROM or disc image of an emulated game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RomEntry {
    /// Relative to the install folder, or absolute.
    pub path: String,
    /// The emulated system, e.g. `psx`, `snes`.
    pub system: String,
    pub label: Option<String>,
    pub region: Option<String>,
    /// For multi-disc games, starting at 1.
    pub disc_number: Option<u32>,
    pub size_bytes: Option<u64>,
    pub blake3: Option<String>,
}

impl RomEntry {
    pub fn new(path: impl Into<String>, system: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            system: system.into(),
            ..Default::default()
        }
    }
}
