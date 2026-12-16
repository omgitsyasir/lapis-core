use std::sync::atomic::Ordering;

use lapis_domain::{InstallOrigin, ProtectionInfo, TransferState, TreeHash};

use super::*;
use crate::EngineEvent;
use crate::test_support::{Bed, Builtin, request, until, wait_until};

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
    let mut stored = play;
    stored[0].id = "play".into();
    assert_eq!(
        (game.state, game.state_detail),
        (GameState::Installed, None)
    );
    assert_eq!(game.actions, stored);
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
async fn versions_are_set_and_repeated_action_ids_refused() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    let version = GameVersion {
        build_id: Some("7".into()),
        ..Default::default()
    };

    let game = engine.set_version(id, Some(version.clone())).await.unwrap();
    assert_eq!(game.version.as_ref(), Some(&version));
    until(&mut events, |e| {
        *e == EngineEvent::GameChanged { game_id: id }
    })
    .await;
    let offered = engine.set_available_version(id, Some(version.clone()));
    assert_eq!(offered.await.unwrap().available_version, Some(version));
    let cleared = engine.set_version(id, None).await.unwrap();
    assert_eq!(cleared.version, None);

    let mut twice = vec![LaunchAction::primary("Play", "game.exe"); 2];
    let named = engine.set_actions(id, twice.clone()).await.unwrap().actions;
    assert_eq!(
        (named[0].id.as_str(), named[1].id.as_str()),
        ("play", "play-2")
    );
    twice[0].id = "same".into();
    twice[1].id = "same".into();
    let refused = engine.set_actions(id, twice).await.unwrap_err();
    assert_eq!(refused.code, "library.invalidAction");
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
async fn a_stopped_update_of_a_needs_action_game_can_still_be_given_one() {
    for stopped in ["cancel", "failure", "restart"] {
        let bed = Bed::new();
        let id = bed.seed(70, |game| {
            game.state = GameState::Staged;
            game.state_detail = Some(NEEDS_ACTION.to_owned());
            game.install_origin = InstallOrigin::Transfer;
            game.actions.clear();
        });
        let provider = Builtin::new("built", stopped != "failure");
        let mut config = bed.config();
        config.providers.push(provider.clone());
        let (mut engine, _) = LapisEngine::open(config).await.unwrap();
        let mut events = engine.subscribe();
        let mut update = bed.transfer(70, "built");
        if stopped == "failure" {
            // What is delivered doesn't hash to this.
            update.expected_tree_hash = TreeHash::from_hex(&"0".repeat(64));
        }
        let job = engine.enqueue(update).await.unwrap().job.id;

        match stopped {
            "failure" => {
                until(&mut events, |e| {
                    matches!(e, EngineEvent::TransferChanged { job }
                        if job.state == TransferState::Failed)
                })
                .await;
            }
            "cancel" => {
                wait_until(|| provider.calls.load(Ordering::SeqCst) == 1).await;
                engine.cancel(job).await.unwrap();
            }
            _ => {
                wait_until(|| provider.calls.load(Ordering::SeqCst) == 1).await;
                engine.shutdown().await;
                engine = bed.open().await.0;
            }
        }
        let game = engine.game(id).await.unwrap().unwrap();
        assert_eq!(
            (game.state, game.state_detail.as_deref()),
            (GameState::Staged, Some(NEEDS_ACTION)),
            "{stopped}"
        );

        let play = vec![LaunchAction::primary("Play", "game.exe")];
        let game = engine.set_actions(id, play).await.unwrap();
        assert_eq!(game.state, GameState::Installed, "{stopped}");
        engine.shutdown().await;
    }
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

    let mut climbing = rules.clone();
    climbing[0].include = vec!["*.sav".into(), "sub/*".into()];
    let mut store = rules.clone();
    store[0].store = Some("a b".into());
    for bad in [climbing, store] {
        let refused = engine.set_save_paths(id, bad).await.unwrap_err();
        assert_eq!(refused.code, "library.invalidSavePath");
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

#[tokio::test]
async fn every_setter_refuses_a_shared_folder_and_keeps_what_was_stored() {
    use lapis_domain::{AchievementSource, ConfigPathRule};
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    for folder in crate::refresh_wide::tests::SHARED {
        let save = vec![SavePathRule::file(*folder, vec![])];
        let refused = engine.set_save_paths(id, save).await.unwrap_err();
        assert_eq!(refused.code, "rules.tooWide", "{folder}");
        let config = vec![ConfigPathRule {
            path: format!("{folder}/*.ini"),
            snapshot: false,
        }];
        let refused = engine.set_config_paths(id, config).await.unwrap_err();
        assert_eq!(refused.code, "rules.tooWide", "{folder}");
        let source = vec![AchievementSource {
            path: format!("{folder}/*/achievements.ini"),
            format: "codex".into(),
        }];
        let refused = engine
            .set_achievement_sources(id, source)
            .await
            .unwrap_err();
        assert_eq!(refused.code, "rules.tooWide", "{folder}");
    }
    let deeper = vec![SavePathRule::file("%DOCUMENTS%/My Games/Foo", vec![])];
    let game = engine.set_save_paths(id, deeper.clone()).await.unwrap();
    assert_eq!(game.save_paths, deeper);
    engine.shutdown().await;
}
