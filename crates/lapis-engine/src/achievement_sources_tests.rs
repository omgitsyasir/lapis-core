use lapis_domain::AchievementSource;
use uuid::Uuid;

use crate::test_support::{Bed, until};
use crate::{AchievementReport, EngineEvent};

fn rule(path: &str, format: &str) -> AchievementSource {
    AchievementSource {
        path: path.to_owned(),
        format: format.to_owned(),
    }
}

const GSE_RULE: &str = "{InstallDir}/steam_settings/saves/*/achievements.json";

#[tokio::test]
async fn valid_rules_are_stored_and_announced() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    let rules = vec![
        rule(GSE_RULE, "gse"),
        rule("%APPDATA%/Steam/CODEX/*/achievements.ini", "codex"),
    ];

    let game = engine
        .set_achievement_sources(id, rules.clone())
        .await
        .unwrap();

    assert_eq!(game.achievement_sources, rules);
    let stored = engine.game(id).await.unwrap().unwrap();
    assert_eq!(stored.achievement_sources, rules);
    let changed = |e: &EngineEvent| matches!(e, EngineEvent::GameChanged { .. });
    assert_eq!(
        until(&mut events, changed).await,
        [EngineEvent::GameChanged { game_id: id }]
    );
    let json = serde_json::to_value(&game).unwrap();
    assert_eq!(json["achievementSources"][0]["format"], "gse");

    let missing = engine.set_achievement_sources(Uuid::new_v4(), rules).await;
    assert_eq!(missing.unwrap_err().code, "game.notFound");
    engine.shutdown().await;
}

#[tokio::test]
async fn refused_rules_carry_their_code_and_change_nothing() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let cases = [
        (
            rule(GSE_RULE, "smartSteamEmu"),
            "achievements.unknownFormat",
        ),
        (
            rule("{InstallDir}/../x.json", "gse"),
            "rules.invalidPattern",
        ),
        (
            rule("{InstallDir}/**/x.json", "gse"),
            "rules.invalidPattern",
        ),
        (rule("", "gse"), "rules.invalidPattern"),
        (rule("{InstallDir}/x/", "gse"), "rules.invalidPattern"),
        (rule("saves/x.json", "gse"), "rules.invalidPattern"),
        (rule("%APP*%/x.json", "gse"), "rules.invalidPattern"),
        (
            rule("%APPDATA%/*/achievements.json", "gse"),
            "rules.tooWide",
        ),
        (rule("{InstallDir}/*/x.ini", "codex"), "rules.tooWide"),
        (
            rule("%USERPROFILE%/Documents/*.ini", "codex"),
            "rules.tooWide",
        ),
    ];
    for (bad, code) in cases {
        let refused = engine.set_achievement_sources(id, vec![bad.clone()]).await;
        assert_eq!(refused.unwrap_err().code, code, "{bad:?}");
        let tested = engine.test_achievement_source(id, bad.clone()).await;
        assert_eq!(tested.unwrap_err().code, code, "{bad:?}");
    }
    let stored = engine.game(id).await.unwrap().unwrap();
    assert!(stored.achievement_sources.is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn the_formats_are_listed_in_order() {
    let bed = Bed::new();
    let (engine, _) = bed.open().await;

    let formats = engine.achievement_formats();

    let ids: Vec<&str> = formats.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["gse", "codex", "rune", "onlineFix", "ali213"]);
    assert!(formats.iter().all(|f| !f.display_name.is_empty()));
    assert!(formats.iter().all(|f| !f.default_paths.is_empty()));
    let json = serde_json::to_value(&formats[0]).unwrap();
    assert_eq!(json["displayName"], "Goldberg / GSE");
    assert!(json["defaultPaths"].is_array());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_dry_run_counts_what_it_reads_and_records_nothing() {
    let bed = Bed::new();
    let id = bed.game(70);
    let saves = "games/70/steam_settings/saves";
    bed.put(
        &format!("{saves}/1/achievements.json"),
        r#"{"A": {"earned": true, "earned_time": 1700000000}, "B": {"earned": false}}"#,
    );
    bed.put(&format!("{saves}/2/achievements.json"), "{ not json");
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();

    let test = engine
        .test_achievement_source(id, rule(GSE_RULE, "gse"))
        .await
        .unwrap();

    assert_eq!(test.matched_files.len(), 2);
    assert_eq!((test.parsed, test.unlocked), (2, 1));
    let error = test.error.unwrap();
    assert_eq!(error.code, "achievements.sourceUnreadable");
    assert!(test.matched_files[0].ends_with("1/achievements.json"));
    let bad = &test.matched_files[1];
    assert!(bad.ends_with("2/achievements.json"), "{bad:?}");
    let named = error.message.starts_with(&format!("{}: ", bad.display()));
    assert!(named, "{}", error.message);
    assert!(events.try_recv().is_err(), "nothing is announced");
    let report = AchievementReport {
        api_name: "A".into(),
        ..Default::default()
    };
    let first = engine.unlock_achievement(id, report).await.unwrap();
    assert!(first.first_unlock, "the dry run recorded nothing");

    let none = engine
        .test_achievement_source(id, rule("{InstallDir}/nothing/*.json", "gse"))
        .await
        .unwrap();
    assert!(none.matched_files.is_empty());
    assert_eq!(serde_json::to_value(&none).unwrap().get("error"), None);
    engine.shutdown().await;
}
