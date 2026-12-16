//! The processor in a launch: fake game runner, real tool runner, mock tools. The game
//! folder is only ever changed through the journaled overlay, and is back as it was after.

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use lapis_domain::{
    GameState, Os, OverlayBinding, OverlayTextFile, PROCESSOR_PROVIDER, ProcessorSettings,
    ProcessorStatus, TreeHash, overlay_bindings_key, processor_settings_key,
};

use super::tools_tests::{self as tools, tool};
use crate::test_support::Fixture;
use crate::{GameLauncher, LaunchEvent, LaunchHandle, LaunchNotice, ProcessorTrigger, TokioRunner};

const ORIGINAL: &str = "MZ";

/// A fixture whose launcher runs the processor's tools for real, with a tool `t` that
/// appends to the executable, chosen for the game.
fn fixture(enabled: bool) -> Fixture {
    let mut f = Fixture::new();
    f.tool_runner = Some(Arc::new(TokioRunner));
    let path = tools::append_in_place(&f.path("tools"));
    let settings = ProcessorSettings {
        tools: vec![tool("t", &path, "{input}")],
    };
    f.store
        .set_setting(&processor_settings_key(), &settings)
        .unwrap();
    f.edit(|g| {
        g.processor.enabled = enabled;
        g.processor.tool_id = Some("t".to_owned());
    });
    f
}

fn tree(f: &Fixture) -> TreeHash {
    lapis_fs::hash_tree(&f.path("game")).unwrap().root
}

fn exe(f: &Fixture) -> Vec<u8> {
    fs::read(f.path("game/game.exe")).unwrap()
}

/// The cached result the game's record names.
fn cached(f: &Fixture) -> Vec<u8> {
    let record = f.entity().processor.record.unwrap();
    assert_eq!(record.status, ProcessorStatus::Applied);
    fs::read(record.output_path.unwrap()).unwrap()
}

fn layers(f: &Fixture) -> Vec<String> {
    let layers = f.entity().overlay.layers;
    layers.into_iter().map(|l| l.provider_key).collect()
}

fn binding(path: &str, text: &str) -> OverlayBinding {
    OverlayBinding {
        extension_id: "emu".to_owned(),
        confirmed: false,
        extra_files: vec![OverlayTextFile {
            path: path.to_owned(),
            text: text.to_owned(),
        }],
    }
}

fn bind(f: &Fixture, binding: OverlayBinding) {
    let key = overlay_bindings_key(f.game);
    f.store.set_setting(&key, &vec![binding]).unwrap();
}

/// Everything of the processor and the overlays is off the folder again.
fn assert_original(f: &Fixture, before: &TreeHash) {
    assert_eq!(exe(f), ORIGINAL.as_bytes());
    assert!(!f.path("game/.lapis-vanilla").exists());
    assert_eq!(tree(f), *before);
    assert!(f.entity().overlay.layers.is_empty());
}

async fn finish(f: &Fixture, handle: LaunchHandle) {
    f.runner.exit(0);
    let summary = tokio::time::timeout(Duration::from_secs(30), handle.wait())
        .await
        .unwrap();
    assert!(summary.errors.is_empty(), "{:?}", summary.errors);
}

#[tokio::test]
async fn the_processed_exe_is_mounted_for_the_run_and_gone_after_it() {
    let f = fixture(true);
    let before = tree(&f);
    let launcher = f.launcher().await;

    let handle = launcher.launch(f.request()).await.unwrap();

    assert!(handle.notices.is_empty(), "{:?}", handle.notices);
    assert_ne!(exe(&f), ORIGINAL.as_bytes());
    assert_eq!(exe(&f), cached(&f));
    assert_eq!(layers(&f), [PROCESSOR_PROVIDER]);
    assert_eq!(f.entity().processor.status, ProcessorStatus::Applied);
    finish(&f, handle).await;
    assert_original(&f, &before);
    assert_eq!(f.state(), GameState::Installed);
}

#[tokio::test]
async fn it_sits_beside_an_emulator_layer() {
    let f = fixture(true);
    let before = tree(&f);
    bind(&f, binding("added/new.txt", "new"));
    let launcher = f.launcher().await;

    let handle = launcher.launch(f.request()).await.unwrap();

    assert_eq!(layers(&f), ["emu", PROCESSOR_PROVIDER]);
    assert_eq!(f.read("game/added/new.txt"), "new");
    assert_eq!(exe(&f), cached(&f));
    finish(&f, handle).await;
    assert_original(&f, &before);
    assert!(!f.path("game/added/new.txt").exists());
}

#[tokio::test]
async fn a_changed_exe_is_processed_again_before_the_game_starts() {
    let f = fixture(true);
    let launcher = f.launcher().await;
    let first = launcher.launch(f.request()).await.unwrap();
    let old = f.entity().processor.record.unwrap();
    finish(&f, first).await;
    f.put("game/game.exe", "MZ-new build");
    let before = tree(&f);
    let mut events = launcher.subscribe();

    let second = launcher.launch(f.request()).await.unwrap();

    let record = f.entity().processor.record.unwrap();
    assert_ne!(record.source_sha256, old.source_sha256);
    assert!(cached(&f).starts_with(b"MZ-new build"));
    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        seen.push(match event {
            LaunchEvent::ProcessorStarted { trigger, .. } => {
                assert_eq!(trigger, ProcessorTrigger::Launch);
                "processorStarted"
            }
            LaunchEvent::ProcessorFinished { record: r, .. } => {
                assert_eq!(r.status, ProcessorStatus::Applied);
                "processorFinished"
            }
            LaunchEvent::Started { .. } => "started",
            other => panic!("unexpected {other:?}"),
        });
    }
    assert_eq!(seen, ["processorStarted", "processorFinished", "started"]);
    f.runner.exit(0);
    second.wait().await;
    assert_eq!(f.read("game/game.exe"), "MZ-new build");
    let _ = before;
}

#[tokio::test]
async fn an_unchanged_exe_is_not_processed_again() {
    let f = fixture(true);
    let launcher = f.launcher().await;
    let first = launcher.launch(f.request()).await.unwrap();
    finish(&f, first).await;
    let mut events = launcher.subscribe();

    let second = launcher.launch(f.request()).await.unwrap();

    assert_eq!(exe(&f), cached(&f));
    while let Ok(event) = events.try_recv() {
        assert!(matches!(event, LaunchEvent::Started { .. }), "{event:?}");
    }
    finish(&f, second).await;
}

#[tokio::test]
async fn an_emulator_claiming_the_exe_wins_and_the_launch_says_so() {
    let f = fixture(true);
    let before = tree(&f);
    bind(&f, binding("game.exe", "emulator exe"));
    let launcher = f.launcher().await;

    let handle = launcher.launch(f.request()).await.unwrap();

    assert_eq!(f.read("game/game.exe"), "emulator exe");
    assert_eq!(layers(&f), ["emu"]);
    let skipped = handle
        .notices
        .iter()
        .any(|n| matches!(n, LaunchNotice::ProcessorSkipped { code, .. } if code == "processor.pathOwned"));
    assert!(skipped, "{:?}", handle.notices);
    finish(&f, handle).await;
    assert_original(&f, &before);
}

#[tokio::test]
async fn a_failed_tool_does_not_stop_the_launch() {
    let f = fixture(true);
    let failing = tools::fail(&f.path("tools"));
    let settings = ProcessorSettings {
        tools: vec![tool("t", &failing, "")],
    };
    f.store
        .set_setting(&processor_settings_key(), &settings)
        .unwrap();
    let before = tree(&f);
    let launcher = f.launcher().await;

    let handle = launcher.launch(f.request()).await.unwrap();

    assert_eq!(exe(&f), ORIGINAL.as_bytes());
    assert!(layers(&f).is_empty());
    let skipped = handle
        .notices
        .iter()
        .any(|n| matches!(n, LaunchNotice::ProcessorSkipped { code, reason } if code == "processor.failed" && reason.contains("code 3")));
    assert!(skipped, "{:?}", handle.notices);
    assert_eq!(f.entity().processor.status, ProcessorStatus::Failed);
    finish(&f, handle).await;
    assert_original(&f, &before);
}

#[tokio::test]
async fn a_disabled_processor_mounts_nothing() {
    let f = fixture(false);
    let launcher = f.launcher().await;
    let mut events = launcher.subscribe();

    let handle = launcher.launch(f.request()).await.unwrap();

    assert_eq!(exe(&f), ORIGINAL.as_bytes());
    assert!(layers(&f).is_empty());
    assert!(handle.notices.is_empty());
    assert_eq!(f.entity().processor.record, None);
    while let Ok(event) = events.try_recv() {
        assert!(matches!(event, LaunchEvent::Started { .. }), "{event:?}");
    }
    finish(&f, handle).await;
}

#[tokio::test]
async fn recovery_after_a_crash_restores_the_original_exe() {
    let f = fixture(true);
    let before = tree(&f);
    let launcher: GameLauncher = f.launcher().await;
    let handle = launcher.launch(f.request()).await.unwrap();
    assert_ne!(exe(&f), ORIGINAL.as_bytes());
    // The engine stops with the game "running"; its process is gone by the next start.
    let session = handle.session_id.unwrap();
    launcher.shutdown().await;
    f.store
        .set_session_process(session, u32::MAX - 7, None)
        .unwrap();

    let (_launcher, report) = f.open_on(Os::Windows).await;

    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(report.stripped_overlays, [f.game]);
    assert_original(&f, &before);
    assert_eq!(f.state(), GameState::Installed);
}
