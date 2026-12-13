use lapis_domain::{DiagnosticFilter, ExtensionKind};
use serde_json::json;

use crate::test_ipc::{Client, Rig, Told};
use crate::test_sidecar::{VERSION, install_package, publisher_key};
use crate::test_support::{Bed, request, wait_until};
use crate::{AchievementReport, LapisEngine};

const HUD: &str = "Hud";

/// Trusted, approved and enabled.
async fn allow(engine: &LapisEngine) {
    let key = publisher_key();
    engine.trust_publisher(&key, "Tester").await.unwrap();
    engine.reload().await.unwrap();
    engine.approve(HUD, VERSION).await.unwrap();
    engine.set_enabled(HUD, true).await.unwrap();
}

fn install_hud(bed: &Bed) {
    install_package(bed, HUD, ExtensionKind::Companion, "companion:hud");
}

#[tokio::test]
async fn an_allowed_hud_runs_beside_the_game_and_hears_what_it_hears() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    install_hud(&rig.bed);
    let engine = rig.open().await;

    // Not yet approved.
    rig.launch(&engine, game).await;
    rig.exit(70);
    wait_until(|| rig.runner.specs().len() == 1).await;
    engine.shutdown().await;
    assert!(rig.runner.companions().is_empty());

    let engine = rig.open().await;
    allow(&engine).await;
    let listed = engine.registry().await.unwrap().companion;
    assert_eq!(listed[0].key, "companion:hud");

    let run = rig.launch(&engine, game).await;
    wait_until(|| !rig.runner.companions().is_empty()).await;
    let hud = rig.runner.companions().remove(0);
    assert_eq!(hud.env["LAPIS_IPC_TOKEN"], run.token);
    assert_eq!(hud.env["LAPIS_IPC_ENDPOINT"], run.endpoint);
    assert_eq!(hud.env["LAPIS_EXTENSION_ID"], HUD);
    assert!(hud.working_dir.ends_with("extension-data/hud"));

    let mut overlay = Client::hello(&Told {
        endpoint: hud.env["LAPIS_IPC_ENDPOINT"].clone(),
        token: hud.env["LAPIS_IPC_TOKEN"].clone(),
    })
    .await;
    // Answered, so the connection is heard from before anything is unlocked.
    overlay
        .call("richPresence", json!({"platform": "steam"}))
        .await;
    let report = AchievementReport {
        api_name: "A".into(),
        ..Default::default()
    };
    engine.unlock_achievement(game, report).await.unwrap();
    let told = overlay.told("achievementUnlocked").await;
    assert_eq!(told["params"]["apiName"], "A");

    // With the game still running.
    engine.shutdown().await;
}

#[tokio::test]
async fn a_disabled_hud_is_not_started() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    install_hud(&rig.bed);
    let engine = rig.open().await;
    allow(&engine).await;
    engine.set_enabled(HUD, false).await.unwrap();

    engine.launch(request(game)).await.unwrap();
    rig.exit(70);
    engine.shutdown().await;
    assert!(rig.runner.companions().is_empty());
}

#[tokio::test]
async fn a_hud_that_cannot_start_is_logged_and_the_game_runs_on() {
    let bed = Bed::new();
    let game = bed.game(70);
    install_hud(&bed);
    let (engine, _) = bed.open().await;
    allow(&engine).await;

    // This runner starts games and answers `Unsupported` for a companion.
    engine.launch(request(game)).await.unwrap();
    let logged = async || {
        let entries = engine.diagnostics(DiagnosticFilter::default()).await;
        let entries = entries.unwrap().into_iter();
        entries
            .filter(|d| d.code == "companion.failed")
            .collect::<Vec<_>>()
    };
    let mut failed = logged().await;
    for _ in 0..2000 {
        if !failed.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        failed = logged().await;
    }
    assert_eq!(failed[0].game, Some(game));
    let token = bed.runner.specs()[0].env["LAPIS_IPC_TOKEN"].clone();
    assert!(!format!("{failed:?}").contains(&token));

    bed.runner.exit(0);
    engine.shutdown().await;
}
