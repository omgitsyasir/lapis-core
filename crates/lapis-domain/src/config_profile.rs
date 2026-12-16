use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ConfigPathRule;

/// Who a config profile is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ConfigTarget {
    Default,
    Device { device_id: String },
    StreamingClient { client_id: String },
}

/// A stored config file and where it goes while the profile is active.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFileSwap {
    /// The file the game reads, in portable form.
    pub live_path: String,
    /// The profile's copy.
    pub stored_path: String,
}

/// A set of config files swapped in for one device or streaming client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigProfile {
    pub id: Uuid,
    pub name: String,
    pub target: ConfigTarget,
    #[serde(default)]
    pub files: Vec<ConfigFileSwap>,
}

impl ConfigProfile {
    pub fn new(name: impl Into<String>, target: ConfigTarget) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            target,
            files: Vec::new(),
        }
    }

    /// The files to swap: the profile's own when it lists any, else one per wildcard-free
    /// config rule, stored under `rules/` with every character outside `[A-Za-z0-9._-]`
    /// replaced by `_`. Wildcard rules name no single file and are skipped.
    pub fn files_or_rules(&self, rules: &[ConfigPathRule]) -> Vec<ConfigFileSwap> {
        if !self.files.is_empty() {
            return self.files.clone();
        }
        rules
            .iter()
            .filter(|rule| !rule.has_wildcard())
            .map(|rule| ConfigFileSwap {
                live_path: rule.path.clone(),
                stored_path: format!("rules/{}", sanitise(&rule.path)),
            })
            .collect()
    }
}

fn sanitise(path: &str) -> String {
    let keep = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    path.chars()
        .map(|c| if keep(c) { c } else { '_' })
        .collect()
}

/// The profile for a launch: the streaming client's, else this device's, else the default.
pub fn select_profile<'a>(
    profiles: &'a [ConfigProfile],
    device_id: &str,
    client_id: Option<&str>,
) -> Option<&'a ConfigProfile> {
    let find =
        |matches: &dyn Fn(&ConfigTarget) -> bool| profiles.iter().find(|p| matches(&p.target));

    client_id
        .and_then(|client| {
            find(&|t| matches!(t, ConfigTarget::StreamingClient { client_id } if client_id == client))
        })
        .or_else(|| {
            find(&|t| matches!(t, ConfigTarget::Device { device_id: d } if d == device_id))
        })
        .or_else(|| find(&|t| *t == ConfigTarget::Default))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_streaming_client_beats_the_device_which_beats_the_default() {
        let profiles = [
            ConfigProfile::new("default", ConfigTarget::Default),
            ConfigProfile::new(
                "pc",
                ConfigTarget::Device {
                    device_id: "pc".into(),
                },
            ),
            ConfigProfile::new(
                "tv",
                ConfigTarget::StreamingClient {
                    client_id: "tv".into(),
                },
            ),
        ];
        let name =
            |device, client| select_profile(&profiles, device, client).map(|p| p.name.as_str());

        assert_eq!(name("pc", Some("tv")), Some("tv"));
        assert_eq!(name("pc", Some("phone")), Some("pc"));
        assert_eq!(name("laptop", None), Some("default"));
    }

    #[test]
    fn files_or_rules_falls_back_to_wildcard_free_rules() {
        let rule = |path: &str, snapshot| ConfigPathRule {
            path: path.into(),
            snapshot,
        };
        let rules = [
            rule("{InstallDir}/cfg/settings.ini", false),
            rule("%APPDATA%/X/*.ini", true),
            rule("~/.x/a b.cfg", true),
        ];
        let mut profile = ConfigProfile::new("tv", ConfigTarget::Default);

        let swaps = profile.files_or_rules(&rules);
        assert_eq!(swaps.len(), 2);
        assert_eq!(swaps[0].live_path, "{InstallDir}/cfg/settings.ini");
        assert_eq!(swaps[0].stored_path, "rules/_InstallDir__cfg_settings.ini");
        assert_eq!(swaps[1].stored_path, "rules/__.x_a_b.cfg");

        let own = ConfigFileSwap {
            live_path: "~/.x/own.cfg".into(),
            stored_path: "own.cfg".into(),
        };
        profile.files = vec![own.clone()];
        assert_eq!(profile.files_or_rules(&rules), vec![own]);
    }

    #[test]
    fn targets_round_trip_with_camel_case_tags() {
        let target = ConfigTarget::StreamingClient {
            client_id: "tv".into(),
        };
        let json = serde_json::to_string(&target).unwrap();

        assert_eq!(json, r#"{"type":"streamingClient","clientId":"tv"}"#);
        assert_eq!(serde_json::from_str::<ConfigTarget>(&json).unwrap(), target);
    }
}
