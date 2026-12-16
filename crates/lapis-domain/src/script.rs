use serde::{Deserialize, Serialize};

use crate::{EMULATOR_SAVES_KEY, Os, SCRIPTS_SETTINGS_KEY, SettingKey};

pub const MAX_SCRIPT_BYTES: usize = 64 * 1024;
pub const MIN_TIMEOUT_SECONDS: u32 = 1;
pub const MAX_TIMEOUT_SECONDS: u32 = 600;
pub const DEFAULT_TIMEOUT_SECONDS: u32 = 60;

/// The setting holding the [`ScriptsSettings`].
pub fn scripts_settings_key() -> SettingKey<ScriptsSettings> {
    SettingKey::fixed(&SCRIPTS_SETTINGS_KEY)
}

/// The setting holding the [`EmulatorSaves`] mode.
pub fn emulator_saves_key() -> SettingKey<EmulatorSaves> {
    SettingKey::fixed(&EMULATOR_SAVES_KEY)
}

/// The interpreter of an inline script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScriptShell {
    Powershell,
    Cmd,
    Sh,
}

impl ScriptShell {
    pub fn default_for(os: Os) -> Self {
        match os {
            Os::Windows => Self::Powershell,
            Os::Linux | Os::Macos => Self::Sh,
        }
    }

    /// `cmd` is Windows only, `sh` is Linux/macOS only, PowerShell runs everywhere.
    pub fn supported_on(self, os: Os) -> bool {
        match self {
            Self::Powershell => true,
            Self::Cmd => os == Os::Windows,
            Self::Sh => os != Os::Windows,
        }
    }
}

/// Why a script hook is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScriptError {
    #[error("a script has either a path or inline text, not both")]
    Both,
    #[error("the script text is larger than {MAX_SCRIPT_BYTES} bytes")]
    TooLarge,
    #[error("the timeout must be {MIN_TIMEOUT_SECONDS} to {MAX_TIMEOUT_SECONDS} seconds, not {0}")]
    Timeout(u32),
    #[error("{shell:?} scripts are not supported on {os:?}")]
    Shell { shell: ScriptShell, os: Os },
    #[error("the script text contains a NUL byte")]
    NulByte,
}

/// A script run around a launch: a file at `path`, or inline text in `script`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScriptHook {
    pub path: String,
    pub arguments: Vec<String>,
    pub timeout_seconds: Option<u32>,
    /// Whether a failure is logged rather than stopping the launch.
    pub continue_on_error: bool,
    /// Inline script text; used instead of `path`.
    pub script: Option<String>,
    /// Interpreter of the inline text; `None` is the host default.
    pub shell: Option<ScriptShell>,
    /// Whether the global hook of the same kind runs first. Ignored on global hooks.
    pub run_global: bool,
}

impl Default for ScriptHook {
    fn default() -> Self {
        Self {
            path: String::new(),
            arguments: Vec::new(),
            timeout_seconds: None,
            continue_on_error: false,
            script: None,
            shell: None,
            run_global: true,
        }
    }
}

impl ScriptHook {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            ..Default::default()
        }
    }

    pub fn inline(text: impl Into<String>, shell: ScriptShell) -> Self {
        Self {
            script: Some(text.into()),
            shell: Some(shell),
            ..Default::default()
        }
    }

    /// Whether it carries non-blank inline text.
    pub fn is_inline(&self) -> bool {
        self.script.as_deref().is_some_and(|s| !s.trim().is_empty())
    }

    /// Whether it runs nothing (it may still carry `run_global`).
    pub fn is_empty(&self) -> bool {
        !self.is_inline() && self.path.trim().is_empty()
    }

    pub fn check(&self, os: Os) -> Result<(), ScriptError> {
        let text = self.script.as_deref().unwrap_or_default();
        if !self.path.trim().is_empty() && !text.trim().is_empty() {
            return Err(ScriptError::Both);
        }
        if text.len() > MAX_SCRIPT_BYTES {
            return Err(ScriptError::TooLarge);
        }
        if text.contains('\0') {
            return Err(ScriptError::NulByte);
        }
        if let Some(t) = self.timeout_seconds
            && !(MIN_TIMEOUT_SECONDS..=MAX_TIMEOUT_SECONDS).contains(&t)
        {
            return Err(ScriptError::Timeout(t));
        }
        if self.is_inline() {
            let shell = self.shell.unwrap_or_else(|| ScriptShell::default_for(os));
            if !shell.supported_on(os) {
                return Err(ScriptError::Shell { shell, os });
            }
        }
        Ok(())
    }
}

/// Which hook of a launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScriptHookKind {
    PreLaunch,
    PostLaunch,
    PostExit,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameScripts {
    pub pre_launch: Option<ScriptHook>,
    pub post_launch: Option<ScriptHook>,
    pub post_exit: Option<ScriptHook>,
}

impl GameScripts {
    pub fn hook(&self, which: ScriptHookKind) -> Option<&ScriptHook> {
        match which {
            ScriptHookKind::PreLaunch => self.pre_launch.as_ref(),
            ScriptHookKind::PostLaunch => self.post_launch.as_ref(),
            ScriptHookKind::PostExit => self.post_exit.as_ref(),
        }
    }

    pub fn check(&self, os: Os) -> Result<(), ScriptError> {
        [&self.pre_launch, &self.post_launch, &self.post_exit]
            .into_iter()
            .flatten()
            .try_for_each(|h| h.check(os))
    }
}

/// Global scripts and their opt-in. `run_global` of the global hooks is ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScriptsSettings {
    /// Scripts run only when this is on.
    pub enabled: bool,
    pub global: GameScripts,
}

/// Where a game's emulated saves live.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EmulatorSaves {
    /// One folder per game under the data folder.
    #[default]
    PerGame,
    /// The emulator's own shared location.
    Shared,
}

#[cfg(test)]
#[path = "script_tests.rs"]
mod tests;
