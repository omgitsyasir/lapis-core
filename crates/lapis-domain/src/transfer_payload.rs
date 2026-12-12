//! What a transfer carries besides its progress.

use serde::{Deserialize, Serialize};

use crate::{GameVersion, LaunchAction, ProtectionInfo, RomEntry, SavePathRule, TreeHash};

/// What came with the files, to fill in a game record that doesn't say.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveredContent {
    pub actions: Vec<LaunchAction>,
    pub roms: Vec<RomEntry>,
    pub save_paths: Vec<SavePathRule>,
    /// Which build the files are.
    #[serde(default)]
    pub version: Option<GameVersion>,
}

/// Verified files being swapped into the destination. While it is set, the job finishes the
/// swap rather than starting over.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingCommit {
    pub tree_hash: TreeHash,
    pub install_size_bytes: u64,
    pub protection: ProtectionInfo,
    /// The destination held an install, which is retired rather than overwritten.
    pub replaces_existing: bool,
}
