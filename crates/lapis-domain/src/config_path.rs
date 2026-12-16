//! Where a game keeps its config files, so they can be swapped per profile and snapshotted.

use serde::{Deserialize, Serialize};

use crate::SavePathRule;

/// One config file pattern.
///
/// `path` uses the save-path variables (`{InstallDir}`, `%APPDATA%`, ...) and may hold `*` and
/// `?` within a segment. With `snapshot` set, the files it names are captured with the game's
/// saves (snapshot category `config`) and put back on restore.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigPathRule {
    pub path: String,
    #[serde(default)]
    pub snapshot: bool,
}

impl ConfigPathRule {
    /// The folder rule a snapshot reads for this pattern; see [`pattern_folder_rule`].
    pub fn snapshot_rule(&self) -> SavePathRule {
        pattern_folder_rule(&self.path)
    }

    /// Whether the pattern holds a `*` or `?` anywhere.
    pub fn has_wildcard(&self) -> bool {
        self.path.contains(['*', '?'])
    }
}

/// The folder a file pattern reads, as a save rule: the fixed segments before the first
/// wildcard, with the file name as an include when the wildcard is only there (or there is
/// none).
pub fn pattern_folder_rule(path: &str) -> SavePathRule {
    let segments: Vec<&str> = path.split(['/', '\\']).collect();
    let last = segments.len().saturating_sub(1);
    let first_wild = segments.iter().position(|s| s.contains(['*', '?']));
    let (folder, include) = match first_wild {
        Some(index) if index < last => (&segments[..index], Vec::new()),
        _ => (
            &segments[..last],
            segments
                .get(last)
                .map(|s| (*s).to_owned())
                .into_iter()
                .collect(),
        ),
    };
    SavePathRule {
        path: folder.join("/"),
        include,
        ..Default::default()
    }
}

#[cfg(test)]
#[path = "config_path_tests.rs"]
mod tests;
