use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::{Arch, CanonicalId, Os, Runtime};

/// What an action starts. Only `Game` actions are chosen without being asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    #[default]
    Game,
    Tool,
    Config,
    Server,
    Editor,
    Other,
}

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
    /// Unique among a game's actions; see [`assign_action_ids`].
    pub id: String,
    /// The DLC the player must own to run it.
    pub requires_dlc: Option<CanonicalId>,
    /// The only branch it is for; `None` for every one.
    pub branch: Option<String>,
    /// What it is built for; `None` if that doesn't matter.
    pub arch: Option<Arch>,
    pub kind: ActionKind,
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

/// Gives every action an id of its own. An id already there is kept by the first action
/// that has it; the others get one made from their name, the same every time.
pub fn assign_action_ids(actions: &mut [LaunchAction]) {
    let mut used: HashSet<String> = actions
        .iter()
        .filter(|a| !a.id.is_empty())
        .map(|a| a.id.clone())
        .collect();
    let mut kept = HashSet::new();
    for action in actions {
        if !action.id.is_empty() && kept.insert(action.id.clone()) {
            continue;
        }
        let base = slug(&action.name);
        let mut id = base.clone();
        let mut n = 1_usize;
        while used.contains(&id) {
            n += 1;
            id = format!("{base}-{n}");
        }
        used.insert(id.clone());
        action.id = id;
    }
}

/// Lowercase ASCII letters and digits, every other run of characters becoming one `-`.
fn slug(name: &str) -> String {
    let words = name.split(|c: char| !c.is_ascii_alphanumeric());
    let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        "action".to_owned()
    } else {
        words.join("-").to_ascii_lowercase()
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

    #[test]
    fn new_members_are_optional_and_named_as_documented() {
        let old: LaunchAction = serde_json::from_str(r#"{"name":"Play"}"#).unwrap();
        assert_eq!((old.id.as_str(), old.kind), ("", ActionKind::Game));
        assert_eq!((old.arch, old.branch, old.requires_dlc), (None, None, None));

        let new = r#"{"kind":"server","arch":"arm64","requiresDlc":"steam:71"}"#;
        let new: LaunchAction = serde_json::from_str(new).unwrap();
        assert_eq!(new.kind, ActionKind::Server);
        assert_eq!(new.arch, Some(Arch::Arm64));
        assert_eq!(new.requires_dlc, Some(CanonicalId::steam(71)));
    }

    #[test]
    fn ids_are_stable_unique_and_keep_explicit_ones() {
        let named = |name: &str, id: &str| LaunchAction {
            name: name.into(),
            id: id.into(),
            ..Default::default()
        };
        let mut actions = vec![
            named("Play (DX 12)!", ""),
            named("Play", ""),
            named("Play", ""),
            named("Other", "play"),
            named("Again", "play"),
            named("\u{2605}", ""),
            named("", ""),
        ];
        let mut again = actions.clone();

        assign_action_ids(&mut actions);

        let ids: Vec<&str> = actions.iter().map(|a| a.id.as_str()).collect();
        let expected = [
            "play-dx-12",
            "play-2",
            "play-3",
            "play",
            "again",
            "action",
            "action-2",
        ];
        assert_eq!(ids, expected);
        assign_action_ids(&mut again);
        assert_eq!(again, actions);
        assign_action_ids(&mut again);
        assert_eq!(again, actions);
    }
}
