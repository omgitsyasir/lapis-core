use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The Wine prefix (or Proton `compatdata` folder) a Windows game runs in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrefixTarget {
    pub prefix: PathBuf,
    /// The Windows user inside the prefix.
    pub user_name: String,
}

impl PrefixTarget {
    pub fn new(prefix: impl Into<PathBuf>, user_name: impl Into<String>) -> Self {
        Self {
            prefix: prefix.into(),
            user_name: user_name.into(),
        }
    }

    /// Proton always runs games as `steamuser`.
    pub fn proton(prefix: impl Into<PathBuf>) -> Self {
        Self::new(prefix, "steamuser")
    }
}
