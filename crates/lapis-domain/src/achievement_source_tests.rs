use super::*;
use crate::{CanonicalId, GameEntity};

#[test]
fn a_source_round_trips_as_path_and_format() {
    let json = r#"{"path":"{InstallDir}/saves/*/achievements.json","format":"gse"}"#;
    let source: AchievementSource = serde_json::from_str(json).unwrap();

    assert_eq!(source.path, "{InstallDir}/saves/*/achievements.json");
    assert_eq!(source.format, "gse");
    assert_eq!(serde_json::to_string(&source).unwrap(), json);
}

#[test]
fn an_old_game_document_has_no_sources() {
    let game = GameEntity::new(CanonicalId::steam(70), "X");
    let mut document = serde_json::to_value(&game).unwrap();
    assert!(document.get("achievementSources").is_some());
    document
        .as_object_mut()
        .unwrap()
        .remove("achievementSources");

    let loaded: GameEntity = serde_json::from_value(document).unwrap();

    assert!(loaded.achievement_sources.is_empty());
}
