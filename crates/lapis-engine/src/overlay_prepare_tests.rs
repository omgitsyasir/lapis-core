//! A pack's `prepare` before each launch: its params, its staged files, and its failures.

use lapis_domain::{
    AchievementDefinition, AchievementProgress, CanonicalId, DiagnosticFilter, DiagnosticLevel,
    DlcEntry, StoreIdentity,
};
use lapis_launch::LaunchNotice;
use serde_json::json;

use super::support::{Act, setup, staged};
use crate::test_support::{Bed, request, wait_until};
use crate::{EngineError, LapisEngine};

#[tokio::test]
async fn the_params_carry_the_game_and_what_the_host_set() {
    let bed = Bed::new();
    bed.put("games/70/emu.dll", "original");
    bed.put("games/70/bin/emu.dll", "original");
    let (engine, sent, id) = setup(&bed, staged(&[]), |_| {}).await;
    let dlc = |key: u64, owned| DlcEntry {
        canonical_id: Some(CanonicalId::steam(key)),
        name: format!("Dlc {key}"),
        owned,
        ..Default::default()
    };
    let mut game = engine.game(id).await.unwrap().unwrap();
    game.dlc = vec![dlc(71, true), dlc(72, false), DlcEntry::default()];
    bed.store().upsert_game(&game).unwrap();
    let defined = |api: &str| AchievementDefinition {
        api_name: api.into(),
        name: api.to_lowercase(),
        hidden: api == "B",
        ..Default::default()
    };
    bed.store()
        .set_achievements(id, &[defined("A"), defined("B")])
        .unwrap();
    let unlock = AchievementProgress {
        unlocked_at: Some(chrono::Utc::now()),
        ..Default::default()
    };
    bed.store()
        .record_achievement(id, "A", "pc", &unlock)
        .unwrap();

    engine.launch(request(id)).await.unwrap();
    bed.runner.exit(0);
    let ended = || {
        let game = bed.store().game(id).unwrap().unwrap();
        !game.state.is_running() && game.overlay.layers.is_empty()
    };
    wait_until(ended).await;
    engine.set_host_language("de-DE").await.unwrap();
    let identity = StoreIdentity {
        platform: "steam".into(),
        user_id: "7656".into(),
        ..Default::default()
    };
    engine.set_store_identity(identity.clone()).await.unwrap();
    engine.launch(request(id)).await.unwrap();

    let sent = sent.lock().unwrap().clone();
    let (first, second) = (&sent[0].0["params"], &sent[1].0["params"]);
    assert_eq!(
        (sent[0].0["method"].clone(), sent[0].0["id"].clone()),
        (json!("prepare"), json!(1))
    );
    assert!(sent[0].1 && sent[1].1, "staging was not empty");
    assert!(first.get("language").is_none() && first.get("storeIdentity").is_none());
    assert_eq!(second["language"], "de-DE");
    assert_eq!(
        second["storeIdentity"],
        serde_json::to_value(&identity).unwrap()
    );
    assert_eq!(first["gameId"], id.to_string());
    assert_eq!(first["canonicalId"], "steam:70");
    assert_eq!(first["title"], "Game 70");
    assert_eq!(first["installDir"], json!(bed.path("games/70")));
    assert!(
        first["stagingDir"]
            .as_str()
            .unwrap()
            .contains("overlay-staging")
    );
    assert_eq!(first["targetDirs"], json!(["", "bin"]));
    assert!(first["metadata"].is_object());
    assert_eq!(first["stats"], json!([]));
    let achievements = first["achievements"].as_array().unwrap();
    assert_eq!(achievements[0]["apiName"], "A");
    assert!(achievements[0]["unlockedAt"].is_string());
    assert_eq!(
        (
            achievements[1]["hidden"].clone(),
            achievements[1].get("unlockedAt")
        ),
        (json!(true), None)
    );
    assert_eq!(
        first["dlc"],
        json!([
            {"canonicalId": "steam:71", "storeId": "71", "name": "Dlc 71", "owned": true},
            {"canonicalId": "steam:72", "storeId": "72", "name": "Dlc 72", "owned": false},
        ])
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn staged_files_go_on_and_come_off_with_the_pack() {
    let bed = Bed::new();
    bed.put("games/70/bin/emu.dll", "original");
    bed.put("games/70/bin/root.txt", "game root");
    let act = staged(&["bin/settings/a.json", "bin/root.txt"]);
    let (engine, _, id) = setup(&bed, act, |_| {}).await;

    engine.launch(request(id)).await.unwrap();

    assert_eq!(bed.read("games/70/bin/emu.dll"), "emulator");
    assert_eq!(bed.read("games/70/bin/settings/a.json"), "staged");
    assert_eq!(bed.read("games/70/bin/root.txt"), "staged");
    let layers = engine.game(id).await.unwrap().unwrap().overlay.layers;
    let file = |path: &str| {
        layers[0]
            .files
            .iter()
            .find(|f| f.relative_path == path)
            .cloned()
    };
    assert!(file("bin/root.txt").unwrap().replaces_original);
    assert!(!file("bin/settings/a.json").unwrap().replaces_original);
    assert!(
        !bed.path(&format!("data/overlay-staging/{id}/prep"))
            .exists()
    );

    bed.runner.exit(0);
    let stripped = || {
        let game = bed.store().game(id).unwrap().unwrap();
        !game.state.is_running() && game.overlay.layers.is_empty()
    };
    wait_until(stripped).await;
    assert!(!bed.path("games/70/bin/settings/a.json").exists());
    assert_eq!(bed.read("games/70/bin/root.txt"), "game root");
    assert_eq!(bed.read("games/70/bin/emu.dll"), "original");
    engine.shutdown().await;
}

/// The launch fails with `code`, nothing starts and the game folder is as it was.
async fn refused(bed: &Bed, engine: &LapisEngine, id: uuid::Uuid, code: &str) -> EngineError {
    let error = engine.launch(request(id)).await.unwrap_err();
    assert_eq!(error.code, code, "{}", error.message);
    assert!(bed.runner.specs().is_empty());
    assert_eq!(bed.read("games/70/bin/emu.dll"), "original");
    assert!(!bed.path("games/70/bin/x").exists());
    let logged = engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    assert!(
        logged
            .iter()
            .any(|d| d.code == code && d.level == DiagnosticLevel::Error)
    );
    error
}

#[tokio::test]
async fn a_failed_prepare_or_a_bad_file_stops_the_launch() {
    let acts = [
        Act::Error,
        Act::Exit,
        Act::Hang,
        Act::Stage(vec![("bin/x/a.txt", "x")], vec!["../bin/x/a.txt"]),
        Act::Stage(vec![("other/a.txt", "x")], vec!["other/a.txt"]),
        staged(&["bin/x/missing.txt", "bin/x/missing.txt"]),
    ];
    for act in acts {
        let bed = Bed::new();
        bed.put("games/70/bin/emu.dll", "original");
        let (engine, _, id) = setup(&bed, act.clone(), |_| {}).await;
        refused(&bed, &engine, id, "overlay.prepareFailed").await;
        engine.shutdown().await;
    }
}

#[tokio::test]
async fn an_optional_prepare_that_fails_only_warns() {
    let bed = Bed::new();
    bed.put("games/70/bin/emu.dll", "original");
    let (engine, _, id) = setup(&bed, Act::Error, |r| r.prepare_optional = true).await;

    let started = engine.launch(request(id)).await.unwrap();

    assert!(started.notices.iter().any(|n| matches!(n,
        LaunchNotice::OverlayPrepareSkipped { code, .. } if code == "overlay.prepareFailed")));
    assert_eq!(bed.read("games/70/bin/emu.dll"), "emulator");
    let layers = engine.game(id).await.unwrap().unwrap().overlay.layers;
    assert_eq!(layers[0].files.len(), 1);
    let logged = engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    assert!(
        logged
            .iter()
            .any(|d| d.code == "launch.notice.overlayPrepareSkipped"
                && d.level == DiagnosticLevel::Warning)
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn a_target_of_no_matching_arch_stops_the_launch() {
    let bed = Bed::new();
    bed.put("games/70/bin/emu.dll", "original");
    let (engine, _, id) = setup(&bed, staged(&[]), |r| {
        r.prepare = false;
        r.replace[0].arch = Some(lapis_domain::MachineArch::X86_64);
    })
    .await;
    let error = refused(&bed, &engine, id, "overlay.archMismatch").await;
    assert!(error.message.contains("bin/emu.dll"));
    engine.shutdown().await;
}
