use std::sync::Arc;

use lapis_domain::{DiagnosticFilter, ExtensionKind};
use lapis_extensions::MANIFEST_NAME;
use serde_json::{Value, json};

use crate::test_ipc::{Client, Rig, Told};
use crate::test_sidecar::install_package;
use crate::test_support::{Bed, request, wait_until};
use crate::{AchievementReport, LapisEngine, MemorySecretStore};

const HUD: &str = "Hud";

/// Enabled.
async fn allow(engine: &LapisEngine) {
    engine.reload().await.unwrap();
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

    // Not yet enabled.
    rig.launch(&engine, game).await;
    rig.exit(70);
    wait_until(|| rig.runner.specs().len() == 1).await;
    engine.shutdown().await;
    assert!(rig.runner.companions().is_empty());

    let engine = rig.open().await;
    allow(&engine).await;
    let data_dir = rig.bed.path("data/extension-data/hud");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::write(data_dir.join("config.json"), b"mine").unwrap();
    let listed = engine.registry().await.unwrap().companion;
    assert_eq!(listed[0].key, "companion:hud");

    let run = rig.launch(&engine, game).await;
    wait_until(|| !rig.runner.companions().is_empty()).await;
    let hud = rig.runner.companions().remove(0);
    assert_eq!(hud.env["LAPIS_IPC_TOKEN"], run.token);
    assert_eq!(hud.env["LAPIS_IPC_ENDPOINT"], run.endpoint);
    assert_eq!(hud.env["LAPIS_EXTENSION_ID"], HUD);
    assert!(hud.working_dir.ends_with("extension-data/hud"));
    let config = std::path::Path::new(&hud.env["LAPIS_EXTENSION_CONFIG"]);
    assert_eq!(config, data_dir.join(".lapis/extension-config.json"));
    assert!(config.is_file());
    assert_eq!(
        std::fs::read(data_dir.join("config.json")).unwrap(),
        b"mine"
    );
    assert!(!hud.env.contains_key("LAPIS_EXTENSION_SECRETS"));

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

/// The HUD with a secret `/key` in its schema.
fn install_hud_with_secret(bed: &Bed) {
    install_hud(bed);
    let path = bed.path(&format!("data/extensions/{HUD}/1.0.0/{MANIFEST_NAME}"));
    let mut manifest: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    manifest["schemaVersion"] = json!(2);
    manifest["configSchema"] = json!({"type": "object", "properties": {
        "key": {"type": "string", "format": "secret"}
    }});
    std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
}

#[tokio::test]
async fn a_hud_gets_its_secrets_or_starts_without_them_and_warns_once() {
    let rig = Rig::new();
    let game = rig.bed.game(70);
    install_hud_with_secret(&rig.bed);
    let secrets = Arc::new(MemorySecretStore::default());
    let mut config = rig.config();
    config.secret_store = secrets.clone();
    let engine = LapisEngine::open(config).await.unwrap().0;
    allow(&engine).await;
    engine
        .set_extension_config(HUD, json!({"key": "hunter2"}))
        .await
        .unwrap();

    rig.launch(&engine, game).await;
    wait_until(|| rig.runner.companions().len() == 1).await;
    let hud = rig.runner.companions().remove(0);
    let passed: Value = serde_json::from_str(&hud.env["LAPIS_EXTENSION_SECRETS"]).unwrap();
    assert_eq!(passed, json!({"/key": "hunter2"}));
    assert!(!format!("{hud:?}").contains("hunter2"));
    rig.exit(70);

    secrets.set_unavailable(true);
    for started in [2, 3] {
        // Once the last run is over.
        for _ in 0..4000 {
            let state = engine.game(game).await.unwrap().unwrap().state;
            if !state.is_running() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        engine.launch(request(game)).await.unwrap();
        wait_until(|| rig.runner.companions().len() == started).await;
        let hud = rig.runner.companions().remove(started - 1);
        assert!(!hud.env.contains_key("LAPIS_EXTENSION_SECRETS"));
        rig.exit(70);
    }
    let entries = engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    let warned: Vec<_> = entries
        .iter()
        .filter(|d| d.code == "extension.secretStoreUnavailable")
        .collect();
    assert_eq!(warned.len(), 1, "{warned:?}");
    engine.shutdown().await;
}
