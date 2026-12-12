use lapis_domain::ProtectionInfo;

use super::*;
use crate::EngineEvent;
use crate::test_support::{Bed, request, until};

fn protected(drm: &[&str], anti_cheat: &[&str]) -> GameMetadata {
    let owned = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect();
    GameMetadata {
        protection: ProtectionInfo {
            drm: owned(drm),
            anti_cheat: owned(anti_cheat),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[tokio::test]
async fn metadata_edits_never_lower_protection() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| {
        game.metadata = protected(&["Denuvo"], &["BattlEye"]);
        game.metadata.description = Some("Mine".into());
    });
    let (engine, _) = bed.open().await;

    let mut other = protected(&["SteamStub"], &[]);
    other.description = Some("Theirs".into());
    other.genres = vec!["Shooter".into()];
    let filled = engine.fill_metadata(id, other).await.unwrap().metadata;
    assert_eq!(filled.description.as_deref(), Some("Mine"));
    assert_eq!(filled.genres, ["Shooter"]);
    assert_eq!(filled.protection.drm, ["Denuvo", "SteamStub"]);

    let set = engine.set_metadata(id, GameMetadata::default()).await;
    let set = set.unwrap().metadata;
    assert_eq!(set.description, None);
    assert!(set.genres.is_empty());
    assert_eq!(set.protection, filled.protection);
    assert_eq!(engine.game(id).await.unwrap().unwrap().metadata, set);

    let missing = engine.set_metadata(Uuid::new_v4(), set).await;
    assert_eq!(missing.unwrap_err().code, "game.notFound");
    engine.shutdown().await;
}

#[tokio::test]
async fn actions_move_a_game_between_installed_and_staged() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    let changed = |e: &EngineEvent| matches!(e, EngineEvent::GameChanged { .. });
    let moved = |state| {
        [
            EngineEvent::GameStateChanged {
                game_id: id,
                state: Some(state),
            },
            EngineEvent::GameChanged { game_id: id },
        ]
    };

    let game = engine.set_actions(id, Vec::new()).await.unwrap();
    assert_eq!(game.state, GameState::Staged);
    assert_eq!(game.state_detail.as_deref(), Some(NEEDS_ACTION));
    assert_eq!(until(&mut events, changed).await, moved(GameState::Staged));

    let play = vec![LaunchAction::primary("Play", "./game.exe")];
    let game = engine.set_actions(id, play.clone()).await.unwrap();
    assert_eq!(
        (game.state, game.state_detail),
        (GameState::Installed, None)
    );
    assert_eq!(game.actions, play);
    assert_eq!(
        until(&mut events, changed).await,
        moved(GameState::Installed)
    );

    let absolute = bed.path("tools/run.exe").to_string_lossy().into_owned();
    let tool = vec![LaunchAction::primary("Tool", absolute)];
    engine.set_actions(id, tool).await.unwrap();
    assert_eq!(
        until(&mut events, changed).await,
        [EngineEvent::GameChanged { game_id: id }]
    );

    for (name, executable) in [
        ("Play", "../game.exe"),
        ("Play", "./../game.exe"),
        ("Play", "bin/../../game.exe"),
        ("Play", ""),
        (" ", "game.exe"),
    ] {
        let bad = vec![LaunchAction::primary(name, executable)];
        let refused = engine.set_actions(id, bad).await.unwrap_err();
        assert_eq!(refused.code, "library.invalidAction", "{executable}");
    }
    engine.shutdown().await;
}

#[tokio::test]
async fn a_game_staged_for_another_reason_stays_staged() {
    let bed = Bed::new();
    let id = bed.seed(70, |game| {
        game.state = GameState::Staged;
        game.state_detail = Some("run the installer".into());
        game.actions.clear();
    });
    let (engine, _) = bed.open().await;

    let play = vec![LaunchAction::primary("Play", "game.exe")];
    let game = engine.set_actions(id, play).await.unwrap();

    assert_eq!(game.state, GameState::Staged);
    assert_eq!(game.state_detail.as_deref(), Some("run the installer"));
    engine.shutdown().await;
}

#[tokio::test]
async fn save_paths_are_not_changed_under_a_run_or_a_restore() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let rules = vec![SavePathRule::file("{InstallDir}/other", vec![])];

    for path in ["", "{InstallDir}/../x", "a\\..\\b"] {
        let bad = vec![SavePathRule::file(path, vec![])];
        let refused = engine.set_save_paths(id, bad).await.unwrap_err();
        assert_eq!(refused.code, "library.invalidSavePath", "{path}");
    }

    engine.launch(request(id)).await.unwrap();
    let refused = engine.set_save_paths(id, rules.clone()).await.unwrap_err();
    assert_eq!(refused.code, "game.running");
    let mut events = engine.subscribe();
    bed.runner.exit(0);
    until(&mut events, |e| matches!(e, EngineEvent::GameExited { .. })).await;

    let marker = format!("data/save-snapshots/{id}/restore.json");
    bed.put(&marker, "{}");
    let refused = engine.set_save_paths(id, rules.clone()).await.unwrap_err();
    assert_eq!(refused.code, "saves.restorePending");
    let kept = engine.game(id).await.unwrap().unwrap().save_paths;
    assert_ne!(kept, rules);

    std::fs::remove_file(bed.path(&marker)).unwrap();
    let game = engine.set_save_paths(id, rules.clone()).await.unwrap();
    assert_eq!(game.save_paths, rules);
    engine.shutdown().await;
}
