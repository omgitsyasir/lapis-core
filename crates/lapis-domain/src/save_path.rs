use serde::{Deserialize, Serialize};

use crate::{Os, Runtime};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavePathKind {
    #[default]
    File,
    Registry,
}

/// Where a game keeps saves, in portable form (`%APPDATA%/Game`, `{InstallDir}/save`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavePathRule {
    pub path: String,
    pub kind: SavePathKind,
    /// The guest OSes the path is written for; empty for all.
    pub os: Vec<Os>,
    pub working_dir: Option<String>,
    pub is_regex: bool,
}

impl SavePathRule {
    pub fn file(path: impl Into<String>, os: Vec<Os>) -> Self {
        Self {
            path: path.into(),
            os,
            ..Default::default()
        }
    }

    /// Whether the rule applies to a game run on `host` with `runtime`. A Windows game under
    /// Wine or Proton uses the Windows rules, inside its prefix.
    pub fn applies_to(&self, host: Os, runtime: Runtime) -> bool {
        self.os.is_empty() || self.os.contains(&runtime.guest_os(host))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_rules_follow_the_game_into_a_prefix() {
        let windows = SavePathRule::file("%APPDATA%/g", vec![Os::Windows]);
        let linux = SavePathRule::file("~/.g", vec![Os::Linux]);

        assert!(windows.applies_to(Os::Linux, Runtime::Proton));
        assert!(!windows.applies_to(Os::Linux, Runtime::Native));
        assert!(!linux.applies_to(Os::Linux, Runtime::Wine));
        assert!(SavePathRule::file("{InstallDir}", vec![]).applies_to(Os::Macos, Runtime::Native));
    }
}
