use std::fs;
use std::path::Path;

use super::*;
use crate::test_support::{Behavior, Fixture, wait_until};
use crate::{LaunchNotice, OverlayApplier, ProcessRunner, ProcessSpec, TokioRunner, liveness};
use chrono::{DateTime, Utc};
use lapis_domain::{
    GameState, Os, OverlayBinding, OverlayManifest, OverlayTextFile, ProtectionInfo, TreeHash,
    overlay_bindings_key,
};
use lapis_fs::{OverlayFile, OverlayRequest, OverlaySource};

#[path = "overlays_restore_tests.rs"]
mod restore;

/// Writes a binding's extra files as its overlay; the pack `broken` is refused.
#[derive(Debug)]
pub(crate) struct FakeOverlays;

impl OverlayApplier for FakeOverlays {
    fn apply(
        &self,
        game_root: &Path,
        binding: &OverlayBinding,
        protection: &ProtectionInfo,
        now: DateTime<Utc>,
    ) -> std::result::Result<OverlayManifest, OverlayRefusal> {
        let refused = |message: String| OverlayRefusal {
            code: "fake.refused",
            message,
        };
        if binding.extension_id == "broken" {
            return Err(refused("broken".to_owned()));
        }
        let files = binding.extra_files.iter().map(|file| OverlayFile {
            path: file.path.clone(),
            source: OverlaySource::Bytes(file.text.clone().into_bytes()),
        });
        let request = OverlayRequest {
            provider: binding.extension_id.clone(),
            version: Some("1".to_owned()),
            files: files.collect(),
            protection: protection.clone(),
            confirmed: binding.confirmed,
            applied_at: now,
        };
        lapis_fs::apply_overlay(game_root, &request).map_err(|e| refused(e.to_string()))
    }
}

/// A replaced save, a replaced config file and an added file.
const FILES: &[(&str, &str)] = &[
    ("save/slot", "overlaid"),
    ("video.ini", "emulator video"),
    ("added/new.txt", "new"),
];

fn binding(id: &str) -> OverlayBinding {
    let files = FILES.iter().map(|&(path, text)| OverlayTextFile {
        path: path.to_owned(),
        text: text.to_owned(),
    });
    OverlayBinding {
        extension_id: id.to_owned(),
        confirmed: false,
        extra_files: files.collect(),
    }
}

fn bind(f: &Fixture, bindings: &[OverlayBinding]) {
    f.store
        .set_setting(&overlay_bindings_key(f.game), &bindings)
        .unwrap();
}

fn marked(f: &Fixture) -> bool {
    let key = marker_key(f.game);
    f.store.setting::<Marker>(&key).unwrap().is_some()
}

fn tree(f: &Fixture) -> TreeHash {
    lapis_fs::hash_tree(&f.path("game")).unwrap().root
}

fn assert_overlaid(f: &Fixture) {
    for (path, text) in FILES {
        assert_eq!(f.read(&format!("game/{path}")), *text, "{path}");
    }
    assert_eq!(f.entity().overlay.layers.len(), 1);
    assert!(marked(f));
}

/// Nothing of an overlay is left, and the host's own config is back.
fn assert_clean(f: &Fixture, before: &TreeHash) {
    let vanilla = fs::read_dir(f.path("game/.lapis-vanilla"));
    let manifests = vanilla
        .into_iter()
        .flatten()
        .filter_map(|e| e.unwrap().file_name().into_string().ok())
        .filter(|name| name.starts_with("overlay-"))
        .count();
    assert_eq!(manifests, 0);
    assert_eq!(f.read("game/save/slot"), "before");
    assert_eq!(f.read("game/video.ini"), "host video");
    assert!(!f.path("game/added/new.txt").exists());
    assert!(!marked(f));
    assert!(f.entity().overlay.layers.is_empty());
    assert_eq!(tree(f), *before);
}

/// Whether any file below `dir` holds exactly `text`.
fn holds(dir: &Path, text: &str) -> bool {
    fs::read_dir(dir).unwrap().any(|entry| {
        let path = entry.unwrap().path();
        if path.is_dir() {
            holds(&path, text)
        } else {
            fs::read(path).unwrap() == text.as_bytes()
        }
    })
}

/// What a stopped engine leaves: a claimed game with its overlay on and `pid`'s session.
fn interrupted(f: &Fixture, pid: u32) {
    f.store.claim_running(f.game).unwrap();
    let marker = Marker {
        install_dir: f.path("game"),
    };
    f.store.set_setting(&marker_key(f.game), &marker).unwrap();
    let protection = ProtectionInfo::default();
    FakeOverlays
        .apply(&f.path("game"), &binding("pack"), &protection, Utc::now())
        .unwrap();
    let session = f.store.start_session(f.game, "pc", Utc::now()).unwrap();
    f.store
        .set_session_process(session.id, pid, liveness::start_mark(pid))
        .unwrap();
}

#[tokio::test]
async fn overlays_are_on_for_the_run_and_off_after_it() {
    let f = Fixture::new();
    let before = tree(&f);
    bind(&f, &[binding("pack")]);
    f.edit(|g| g.scripts.pre_launch = f.hook("pre"));
    let seen = f.path("seen");
    let (slot, note) = (f.path("game/save/slot"), seen.clone());
    f.runner.on_run("pre", move |_| {
        fs::copy(&slot, &note).unwrap();
    });
    let launcher = f.launcher().await;

    let handle = launcher.launch(f.request()).await.unwrap();

    assert_overlaid(&f);
    assert_eq!(f.read("seen"), "overlaid");
    let snapshots = f.path("data/save-snapshots");
    assert!(holds(&snapshots, "before") && !holds(&snapshots, "overlaid"));

    f.runner.exit(0);
    let summary = handle.wait().await;
    assert!(summary.errors.is_empty(), "{:?}", summary.errors);
    assert_eq!(summary.save_id, None);
    assert_clean(&f, &before);
}

#[tokio::test]
async fn a_launch_that_fails_leaves_nothing_on() {
    for case in ["spawn", "hook", "second"] {
        let f = Fixture::new();
        let before = tree(&f);
        match case {
            "spawn" => f.runner.set("game.exe", Behavior::SpawnError),
            "hook" => {
                f.edit(|g| g.scripts.pre_launch = f.hook("pre"));
                f.runner.set("pre", Behavior::Exit(1));
            }
            _ => {}
        }
        if case == "second" {
            bind(&f, &[binding("pack"), binding("broken")]);
        } else {
            bind(&f, &[binding("pack")]);
        }
        let launcher = f.launcher().await;

        let failure = launcher.launch(f.request()).await.unwrap_err();

        if case == "second" {
            assert!(matches!(
                failure.error,
                LaunchError::Overlay { extension_id, code: "fake.refused", .. }
                    if extension_id == "broken"
            ));
        }
        if case != "spawn" {
            assert!(!f.runner.started().contains(&"game.exe".to_owned()));
        }
        assert_eq!(f.state(), GameState::Installed, "{case}");
        assert_clean(&f, &before);
    }
}

#[tokio::test]
async fn recovery_and_forgetting_take_overlays_off() {
    let f = Fixture::new();
    let before = tree(&f);
    interrupted(&f, u32::MAX - 7);

    let (launcher, report) = f.open_on(Os::Windows).await;

    assert_eq!(report.stripped_overlays, [f.game]);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_clean(&f, &before);

    launcher.shutdown().await;
    interrupted(&f, std::process::id());
    let (launcher, report) = f.open_on(Os::Windows).await;
    assert!(report.stripped_overlays.is_empty());

    launcher.forget_run(f.game).await.unwrap();

    assert_clean(&f, &before);
}

#[tokio::test]
async fn a_live_orphan_keeps_its_overlay_until_it_ends() {
    let f = Fixture::new();
    let before = tree(&f);
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        ("pwsh", &["-NoProfile", "-Command", "Start-Sleep 120"])
    } else {
        ("sleep", &["120"])
    };
    let spec = ProcessSpec {
        program: program.to_owned(),
        args: args.iter().map(|&a| a.to_owned()).collect(),
        working_dir: f.path("home"),
        ..Default::default()
    };
    fs::create_dir_all(f.path("home")).unwrap();
    let mut process = TokioRunner.spawn(&spec).unwrap();
    interrupted(&f, process.id().unwrap());

    let (_launcher, report) = f.open_on(Os::Windows).await;

    assert_eq!(report.still_running, [f.game]);
    assert!(report.stripped_overlays.is_empty());
    assert_eq!(f.read("game/save/slot"), "overlaid");
    assert!(marked(&f));

    process.kill().await.unwrap();
    process.wait().await.unwrap();
    wait_until(|| f.state() == GameState::Installed).await;
    assert_clean(&f, &before);
}

#[tokio::test]
async fn shutting_down_leaves_a_running_games_overlay() {
    let f = Fixture::new();
    bind(&f, &[binding("pack")]);
    let launcher = f.launcher().await;
    launcher.launch(f.request()).await.unwrap();

    launcher.shutdown().await;

    assert_overlaid(&f);
}

#[tokio::test]
async fn a_marker_for_a_folder_the_game_left_does_not_block_it() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    let gone = Marker {
        install_dir: f.path("gone"),
    };
    f.store.set_setting(&marker_key(f.game), &gone).unwrap();

    let handle = launcher.launch(f.request()).await.unwrap();

    assert!(!handle.notices.contains(&LaunchNotice::OverlayRemoved));
    assert!(!marked(&f));
    // With nothing bound, nothing of an overlay is made.
    assert!(!f.path("game/.lapis-vanilla").exists());
    f.runner.exit(0);
    handle.wait().await;
}
