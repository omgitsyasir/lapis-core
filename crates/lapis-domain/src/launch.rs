use serde::{Deserialize, Serialize};

use crate::{Os, Runtime};

/// One way to start a game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LaunchAction {
    pub name: String,
    /// Relative to the install folder, or absolute.
    pub executable: String,
    pub arguments: Vec<String>,
    pub working_dir: Option<String>,
    pub is_primary: bool,
    /// Host OSes it applies to; empty for all.
    pub os: Vec<Os>,
    pub runtime: Runtime,
}

impl LaunchAction {
    pub fn primary(name: impl Into<String>, executable: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            executable: executable.into(),
            is_primary: true,
            ..Default::default()
        }
    }
}

/// A script run around a launch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScriptHook {
    pub path: String,
    pub arguments: Vec<String>,
    pub timeout_seconds: Option<u32>,
    /// Whether a failure is logged rather than stopping the launch.
    pub continue_on_error: bool,
}

impl ScriptHook {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameScripts {
    pub pre_launch: Option<ScriptHook>,
    pub post_launch: Option<ScriptHook>,
    pub post_exit: Option<ScriptHook>,
}
