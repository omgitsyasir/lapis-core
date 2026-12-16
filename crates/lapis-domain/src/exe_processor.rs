//! The executable processor: user-configured command line tools that process a copy of a
//! game's executable. Lapis ships none. These are the settings, the per-game choice and the
//! outcome of a run; the running itself lives in `lapis-launch`.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{
    ActionKind, GameEntity, MAX_TIMEOUT_SECONDS, MIN_TIMEOUT_SECONDS, PROCESSOR_SETTINGS_KEY,
    SettingKey,
};

/// The setting holding the [`ProcessorSettings`].
pub fn processor_settings_key() -> SettingKey<ProcessorSettings> {
    SettingKey::fixed(&PROCESSOR_SETTINGS_KEY)
}
/// The `lapis-fs` overlay provider the processed executable is mounted as.
pub const PROCESSOR_PROVIDER: &str = "lapis-exe-processor";
pub const MAX_PROCESSOR_TOOLS: usize = 32;
pub const DEFAULT_PROCESSOR_TIMEOUT_SECONDS: u32 = 120;
/// The tool timeout bounds are the script ones.
pub const MIN_PROCESSOR_TIMEOUT_SECONDS: u32 = MIN_TIMEOUT_SECONDS;
pub const MAX_PROCESSOR_TIMEOUT_SECONDS: u32 = MAX_TIMEOUT_SECONDS;

/// One tool the player set up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProcessorTool {
    /// Unique among the tools, case-insensitively; names its cache folder.
    pub id: String,
    pub name: String,
    /// Absolute path of the program or script.
    pub path: String,
    /// A command line template: see [`crate::split_args`].
    pub args: String,
    /// Where the tool's result is, relative to its work folder; `{exeName}` is the
    /// executable's file name and `*`/`?` match within one path segment.
    pub output_pattern: String,
    pub timeout_sec: u32,
}

impl Default for ProcessorTool {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            path: String::new(),
            args: String::new(),
            output_pattern: "{exeName}".to_owned(),
            timeout_sec: DEFAULT_PROCESSOR_TIMEOUT_SECONDS,
        }
    }
}

/// Every tool; the player picks one per game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProcessorSettings {
    pub tools: Vec<ProcessorTool>,
}

impl ProcessorSettings {
    pub fn tool(&self, id: &str) -> Option<&ProcessorTool> {
        self.tools.iter().find(|t| t.id == id)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProcessorStatus {
    /// The tool's output is cached and mounted at launch.
    Applied,
    /// The tool ran and had nothing to change.
    NotNeeded,
    Failed,
    #[default]
    Off,
    /// Enabled, but not run for the current executable yet.
    Pending,
}

/// What the last run did. Only `Applied`, `NotNeeded` and `Failed` are ever stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessorRecord {
    pub status: ProcessorStatus,
    /// Of the original executable, lowercase hex.
    pub source_sha256: String,
    pub tool_id: String,
    /// The cached result, when `Applied`.
    #[serde(default)]
    pub output_path: Option<PathBuf>,
    pub ran_at: DateTime<Utc>,
    #[serde(default)]
    pub message: Option<String>,
}

/// A game's processor choice and the last run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameProcessor {
    pub enabled: bool,
    pub tool_id: Option<String>,
    /// Relative to the install folder; `None` is [`default_processor_exe`].
    pub exe: Option<String>,
    pub status: ProcessorStatus,
    pub record: Option<ProcessorRecord>,
}

impl GameProcessor {
    /// The record that belongs to the chosen tool.
    pub fn current_record(&self) -> Option<&ProcessorRecord> {
        let tool = self.tool_id.as_deref()?;
        self.record.as_ref().filter(|r| r.tool_id == tool)
    }

    /// Sets `status` from the choice and the record.
    pub fn refresh_status(&mut self) {
        self.status = if !self.enabled {
            ProcessorStatus::Off
        } else {
            self.current_record()
                .map_or(ProcessorStatus::Pending, |r| r.status)
        };
    }

    /// Whether the tool has to run for an executable with `current_sha`. A failed or
    /// unneeded record for the same executable and tool is final: it is not retried at
    /// every launch.
    pub fn needs_run(&self, current_sha: &str) -> bool {
        if !self.enabled || self.tool_id.is_none() {
            return false;
        }
        self.current_record()
            .is_none_or(|r| r.source_sha256 != current_sha)
    }
}

/// The executable of the first primary game action, else of the first game action, relative
/// to `game.install_dir` with `/` separators. An absolute one outside it gives `None`.
pub fn default_processor_exe(game: &GameEntity) -> Option<String> {
    let games = || game.actions.iter().filter(|a| a.kind == ActionKind::Game);
    let action = games().find(|a| a.is_primary).or_else(|| games().next())?;
    relative_exe(&action.executable, game.install_dir.as_deref())
}

fn relative_exe(executable: &str, install_dir: Option<&Path>) -> Option<String> {
    let exe = executable.trim().replace('\\', "/");
    if exe.is_empty() {
        return None;
    }
    if !is_absolute(&exe) {
        return Some(exe.strip_prefix("./").unwrap_or(&exe).to_owned());
    }
    let dir = install_dir?.to_string_lossy().replace('\\', "/");
    let dir = dir.trim_end_matches('/');
    let windows = dir.as_bytes().get(1) == Some(&b':');
    let head = exe.get(..dir.len())?;
    let same = if windows {
        head.eq_ignore_ascii_case(dir)
    } else {
        head == dir
    };
    let rest = exe[dir.len()..].strip_prefix('/')?;
    (same && !dir.is_empty() && !rest.is_empty()).then(|| rest.to_owned())
}

fn is_absolute(path: &str) -> bool {
    path.starts_with('/') || path.as_bytes().get(1) == Some(&b':')
}

#[cfg(test)]
#[path = "exe_processor_tests.rs"]
mod tests;
