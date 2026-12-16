use super::*;
use crate::{CanonicalId, GameEntity};

#[test]
fn a_rule_round_trips_as_path_and_snapshot() {
    let json = r#"{"path":"{InstallDir}/cfg/settings.ini","snapshot":true}"#;
    let rule: ConfigPathRule = serde_json::from_str(json).unwrap();

    assert_eq!(rule.path, "{InstallDir}/cfg/settings.ini");
    assert!(rule.snapshot);
    assert_eq!(serde_json::to_string(&rule).unwrap(), json);
}

#[test]
fn a_missing_snapshot_flag_is_false() {
    let rule: ConfigPathRule = serde_json::from_str(r#"{"path":"~/.x/a.cfg"}"#).unwrap();

    assert!(!rule.snapshot);
}

#[test]
fn an_old_game_document_has_no_config_paths() {
    let game = GameEntity::new(CanonicalId::steam(70), "X");
    let mut document = serde_json::to_value(&game).unwrap();
    assert!(document.get("configPaths").is_some());
    document.as_object_mut().unwrap().remove("configPaths");

    let loaded: GameEntity = serde_json::from_value(document).unwrap();

    assert!(loaded.config_paths.is_empty());
}

#[test]
fn the_folder_rule_stops_at_the_first_wildcard() {
    let plain = pattern_folder_rule("{InstallDir}/cfg/settings.ini");
    assert_eq!(plain.path, "{InstallDir}/cfg");
    assert_eq!(plain.include, vec!["settings.ini".to_owned()]);

    let name = pattern_folder_rule("%APPDATA%/X/*.ini");
    assert_eq!(name.path, "%APPDATA%/X");
    assert_eq!(name.include, vec!["*.ini".to_owned()]);

    let folder = pattern_folder_rule("{InstallDir}/p*/cfg/a.ini");
    assert_eq!(folder.path, "{InstallDir}");
    assert!(folder.include.is_empty());

    let rule = ConfigPathRule {
        path: "{InstallDir}/a.ini".into(),
        snapshot: true,
    };
    assert_eq!(rule.snapshot_rule().path, "{InstallDir}");
    assert!(!rule.has_wildcard());
}
