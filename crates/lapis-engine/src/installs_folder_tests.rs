//! Installing from a folder, and uninstalling.

use std::sync::atomic::Ordering;

use lapis_domain::{ExtensionSource, GameState};

use super::*;
use crate::test_sidecar::{FakeSidecars, install_depot};

/// An unpacked copy of [`package`] in `in/pkg`.
fn unpacked(bed: &Bed, version: &str) -> std::path::PathBuf {
    bed.put("in/pkg/data.json", "{}");
    let json = serde_json::to_string(&manifest(version)).unwrap();
    bed.put("in/pkg/lapis-extension.json", &json);
    bed.path("in/pkg")
}

fn put_zip(bed: &Bed, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    bed.put(name, "");
    fs::write(bed.path(name), bytes).unwrap();
    bed.path(name)
}

#[tokio::test]
async fn a_folder_installs_disabled_with_its_source() {
    let bed = Bed::new();
    let source = Arc::new(Source::default());
    let engine = open(&bed, &source).await;
    let mut events = engine.subscribe();

    let installed = engine
        .install_extension_folder(&unpacked(&bed, "1.0.0"))
        .await
        .unwrap();
    assert_eq!(installed.source, ExtensionSource::Folder);
    assert!(!installed.enabled);
    until(&mut events, |e| *e == EngineEvent::ExtensionsChanged).await;

    // A file may replace a folder install, and is recorded as a file.
    let file = put_zip(&bed, "in/data.zip", &package("2.0.0"));
    let replaced = engine.install_extension_file(&file).await.unwrap();
    assert_eq!(replaced.source, ExtensionSource::File);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_bad_folder_or_a_removed_kind_says_why() {
    let bed = Bed::new();
    let source = Arc::new(Source::default());
    let engine = open(&bed, &source).await;
    let folder = unpacked(&bed, "1.0.0");

    bed.put("in/pkg/extra.txt", "x");
    let refused = engine.install_extension_folder(&folder).await.unwrap_err();
    assert_eq!(refused.code, "extension.integrity", "{}", refused.message);
    fs::remove_file(bed.path("in/pkg/extra.txt")).unwrap();
    bed.put("in/pkg/data.json", "{]");
    let refused = engine.install_extension_folder(&folder).await.unwrap_err();
    assert_eq!(refused.code, "extension.integrity", "{}", refused.message);
    fs::remove_file(bed.path("in/pkg/lapis-extension.json")).unwrap();
    let refused = engine.install_extension_folder(&folder).await.unwrap_err();
    assert_eq!(refused.code, "extension.invalidManifest");

    let mut old = serde_json::to_value(manifest("1.0.0")).unwrap();
    old["schemaVersion"] = 1.into();
    old["kind"] = "Preset".into();
    old["provides"] = serde_json::json!(["preset:data"]);
    let old = serde_json::to_vec(&old).unwrap();
    let bytes = zip(&[("lapis-extension.json", &old), ("data.json", b"{}")]);
    let file = put_zip(&bed, "in/old.zip", &bytes);
    let refused = engine.install_extension_file(&file).await.unwrap_err();
    assert_eq!(
        refused.code, "extension.unsupportedKind",
        "{}",
        refused.message
    );
    assert!(engine.extensions().await.unwrap().extensions.is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn uninstalling_removes_the_package_and_its_origin() {
    let bed = Bed::new();
    let source = Arc::new(Source::default());
    source.publish("1.0.0");
    let engine = open(&bed, &source).await;
    let installed = engine
        .install_extension("o/r", Default::default())
        .await
        .unwrap();
    assert_eq!(installed.source, ExtensionSource::Github);
    let mut events = engine.subscribe();

    engine.uninstall_extension("data").await.unwrap();
    until(&mut events, |e| *e == EngineEvent::ExtensionsChanged).await;
    assert!(!bed.path("data/extensions/data").exists());
    assert!(engine.extensions().await.unwrap().extensions.is_empty());
    assert!(
        engine
            .check_extension_updates(Default::default())
            .await
            .unwrap()
            .is_empty()
    );

    let missing = engine.uninstall_extension("data").await.unwrap_err();
    assert_eq!(missing.code, "extension.notFound");
    engine.shutdown().await;
}

#[tokio::test]
async fn an_extension_in_use_is_not_uninstalled() {
    let bed = Bed::new();
    let sidecars = Arc::new(FakeSidecars {
        hangs: true,
        ..Default::default()
    });
    let mut config = bed.config();
    config.sidecar_runner = sidecars.clone();
    let engine = LapisEngine::open(config).await.unwrap().0;
    install_depot(&bed);
    engine.reload().await.unwrap();
    engine
        .set_enabled(crate::test_sidecar::ID, true)
        .await
        .unwrap();

    engine.enqueue(bed.transfer(1, "depot")).await.unwrap();
    wait_until(|| sidecars.requests.load(Ordering::SeqCst) == 1).await;
    let refused = engine.uninstall_extension("depot").await.unwrap_err();
    assert_eq!(refused.code, "extension.inUse");
    assert!(bed.path("data/extensions/Depot").is_dir());
    engine.shutdown().await;
}

#[tokio::test]
async fn a_companion_is_not_uninstalled_while_a_game_runs() {
    let bed = Bed::new();
    let game = bed.game(70);
    let (engine, _) = bed.open().await;
    let kind = lapis_domain::ExtensionKind::Companion;
    crate::test_sidecar::install_package(&bed, "Hud", kind, "companion:hud");
    engine.reload().await.unwrap();
    let mut events = engine.subscribe();
    let state = |wanted: GameState| move |e: &EngineEvent| matches!(e, EngineEvent::GameStateChanged { state: Some(s), .. } if *s == wanted);

    engine
        .launch(crate::test_support::request(game))
        .await
        .unwrap();
    until(&mut events, state(GameState::Running)).await;
    let refused = engine.uninstall_extension("hud").await.unwrap_err();
    assert_eq!(refused.code, "extension.inUse");

    bed.runner.exit(0);
    until(&mut events, state(GameState::Installed)).await;
    engine.uninstall_extension("hud").await.unwrap();
    assert!(!bed.path("data/extensions/Hud").exists());
    engine.shutdown().await;
}
