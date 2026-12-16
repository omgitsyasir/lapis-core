//! What kind of files a snapshot location holds: saves, snapshotted config, emulator saves.

use serde::{Deserialize, Serialize};

/// The kind of a snapshot location. Saves come first wherever files are ordered.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "camelCase")]
pub enum SnapshotCategory {
    /// A save path rule; omitted from snapshot manifests.
    #[default]
    Save,
    /// A config path rule with `snapshot` set.
    Config,
    /// The per-game emulator save folder.
    Emulator,
}

impl SnapshotCategory {
    pub fn is_save(&self) -> bool {
        *self == Self::Save
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Save => "save",
            Self::Config => "config",
            Self::Emulator => "emulator",
        }
    }
}
