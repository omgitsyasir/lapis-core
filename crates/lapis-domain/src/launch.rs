use std::collections::BTreeMap;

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
    /// Added to the environment the game inherits.
    pub env: BTreeMap<String, String>,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_action_env_is_optional_and_round_trips() {
        let old: LaunchAction = serde_json::from_str(r#"{"name":"Play"}"#).unwrap();
        assert!(old.env.is_empty());

        let mut action = LaunchAction::primary("Play", "game.exe");
        action.env.insert("DXVK_HUD".into(), "fps".into());
        let json = serde_json::to_string(&action).unwrap();
        assert_eq!(serde_json::from_str::<LaunchAction>(&json).unwrap(), action);
    }
}
