//! What hosts see of a dry run of one config path rule.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// What a config path rule names now. Nothing is recorded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigPathTest {
    /// Sorted.
    pub matched_files: Vec<PathBuf>,
    /// The summed size of the matched files.
    pub total_bytes: u64,
}
