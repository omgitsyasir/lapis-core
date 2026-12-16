use super::*;

#[test]
fn suggestions_serialize_in_camel_case() {
    let suggestions = RuleSuggestions {
        save_paths: vec![RuleSuggestion::new(
            SavePathRule::file("%APPDATA%/Game", vec![]),
            "Ludusavi manifest: Game",
        )],
        config_paths: vec![RuleSuggestion::new(
            ConfigPathRule {
                path: "{InstallDir}/game.ini".into(),
                snapshot: false,
            },
            "config file in the install folder",
        )],
        ..Default::default()
    };
    let json = serde_json::to_value(&suggestions).unwrap();

    assert_eq!(json["savePaths"][0]["rule"]["path"], "%APPDATA%/Game");
    assert_eq!(
        json["configPaths"][0]["reason"],
        "config file in the install folder"
    );
    assert_eq!(json["achievementSources"], serde_json::json!([]));
    assert_eq!(
        serde_json::from_value::<RuleSuggestions>(json).unwrap(),
        suggestions
    );
}

#[test]
fn missing_members_read_as_empty() {
    let read: RuleSuggestions = serde_json::from_str("{}").unwrap();

    assert_eq!(read, RuleSuggestions::default());
}
