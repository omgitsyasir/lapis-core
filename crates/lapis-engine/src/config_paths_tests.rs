use lapis_domain::ConfigPathRule;
use uuid::Uuid;

use crate::EngineEvent;
use crate::test_support::{Bed, request, until};

fn rule(path: &str, snapshot: bool) -> ConfigPathRule {
    ConfigPathRule {
        path: path.to_owned(),
        snapshot,
    }
}

#[tokio::test]
async fn valid_rules_are_stored_announced_and_kept() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    let rules = vec![
        rule("{InstallDir}/cfg/settings.ini", true),
        rule("{InstallDir}/cfg/*.json", false),
    ];

    let game = engine.set_config_paths(id, rules.clone()).await.unwrap();

    assert_eq!(game.config_paths, rules);
    let changed = |e: &EngineEvent| matches!(e, EngineEvent::GameChanged { .. });
    assert_eq!(
        until(&mut events, changed).await,
        [EngineEvent::GameChanged { game_id: id }]
    );
    let json = serde_json::to_value(&game).unwrap();
    assert_eq!(json["configPaths"][0]["snapshot"], true);
    let missing = engine.set_config_paths(Uuid::new_v4(), rules.clone()).await;
    assert_eq!(missing.unwrap_err().code, "game.notFound");
    engine.shutdown().await;

    let (engine, _) = bed.open().await;
    let stored = engine.game(id).await.unwrap().unwrap();
    assert_eq!(stored.config_paths, rules);
    engine.shutdown().await;
}

#[tokio::test]
async fn refused_rules_change_nothing() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let cases = [
        (rule("{InstallDir}/../x.ini", false), "rules.invalidPattern"),
        (rule("{InstallDir}/p/*/x.ini", true), "rules.invalidPattern"),
        (rule("%APPDATA%/*.ini", false), "rules.tooWide"),
    ];
    for (bad, code) in cases {
        let refused = engine.set_config_paths(id, vec![bad]).await.unwrap_err();
        assert_eq!(refused.code, code);
    }
    let game = engine.game(id).await.unwrap().unwrap();
    assert!(game.config_paths.is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn rules_are_not_changed_under_a_run_or_a_restore() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let rules = vec![rule("{InstallDir}/a.ini", true)];

    engine.launch(request(id)).await.unwrap();
    let refused = engine
        .set_config_paths(id, rules.clone())
        .await
        .unwrap_err();
    assert_eq!(refused.code, "game.running");
    let mut events = engine.subscribe();
    bed.runner.exit(0);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;

    let marker = format!("data/save-snapshots/{id}/restore.json");
    bed.put(&marker, "{}");
    let refused = engine
        .set_config_paths(id, rules.clone())
        .await
        .unwrap_err();
    assert_eq!(refused.code, "saves.restorePending");
    std::fs::remove_file(bed.path(&marker)).unwrap();
    let game = engine.set_config_paths(id, rules.clone()).await.unwrap();
    assert_eq!(game.config_paths, rules);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_dry_run_lists_and_sizes_what_it_matches() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("games/70/cfg/b.ini", "12345");
    bed.put("games/70/cfg/a.ini", "123");
    let (engine, _) = bed.open().await;
    let before = engine.game(id).await.unwrap().unwrap();
    let history = engine.save_history(id, 50).await.unwrap().len();
    let mut events = engine.subscribe();

    let test = engine
        .test_config_path(id, rule("{InstallDir}/cfg/*.ini", true))
        .await
        .unwrap();

    assert_eq!(test.matched_files.len(), 2);
    assert!(test.matched_files[0].ends_with("cfg/a.ini"));
    assert!(test.matched_files[1].ends_with("cfg/b.ini"));
    assert_eq!(test.total_bytes, 8);
    let json = serde_json::to_value(&test).unwrap();
    assert_eq!(json["totalBytes"], 8);

    let none = engine
        .test_config_path(id, rule("{InstallDir}/nothing/*.ini", false))
        .await
        .unwrap();
    assert!(none.matched_files.is_empty());
    assert_eq!(none.total_bytes, 0);

    let bad = engine
        .test_config_path(id, rule("{InstallDir}/../x.ini", false))
        .await
        .unwrap_err();
    assert_eq!(bad.code, "rules.invalidPattern");

    assert!(events.try_recv().is_err(), "nothing is announced");
    assert_eq!(engine.game(id).await.unwrap().unwrap(), before);
    assert_eq!(engine.save_history(id, 50).await.unwrap().len(), history);
    engine.shutdown().await;
}
