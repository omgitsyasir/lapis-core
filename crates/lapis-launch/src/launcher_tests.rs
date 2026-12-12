use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use lapis_domain::{GameState, ProtectionInfo};
use lapis_fs::{OverlayFile, OverlayRequest, OverlaySource, apply_overlay};
use lapis_saves::{ResolveContext, SaveSession, SnapshotStore, resolve_rules};

use super::*;
use crate::test_support::{Behavior, Fixture, wait_until};

#[tokio::test]
async fn a_running_game_cannot_be_launched_twice() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    let first = launcher.launch(f.request()).await.unwrap();

    let failure = launcher.launch(f.request()).await.unwrap_err();
    assert!(matches!(failure.error, LaunchError::AlreadyRunning(id) if id == f.game));
    assert_eq!(f.state(), GameState::Running);
    assert_eq!(f.read("game/video.ini"), "tv video");
    assert_eq!(f.store.list_open_sessions().unwrap().len(), 1);
    assert_eq!(f.runner.started(), ["game.exe"]);

    f.runner.exit(0);
    assert_eq!(first.wait().await.errors, Vec::<String>::new());
    assert_eq!(f.state(), GameState::Installed);
}

#[tokio::test]
async fn a_protected_overlay_that_cannot_be_stripped_blocks_the_launch() {
    let f = Fixture::new();
    f.put("game/steam_api.dll", "original");
    apply_overlay(
        &f.path("game"),
        &OverlayRequest {
            provider: "lapis-emu-steam".to_owned(),
            version: None,
            files: vec![OverlayFile {
                path: "steam_api.dll".to_owned(),
                source: OverlaySource::Bytes(b"emulator".to_vec()),
            }],
            protection: ProtectionInfo::default(),
            confirmed: false,
            applied_at: Utc::now(),
        },
    )
    .unwrap();
    std::fs::remove_file(f.path("game/.lapis-vanilla/files/steam_api.dll")).unwrap();
    f.edit(|g| {
        g.metadata.protection.drm = vec!["Denuvo".to_owned()];
        g.scripts.pre_launch = f.hook("pre");
    });

    let failure = f.launcher().await.launch(f.request()).await.unwrap_err();

    assert!(matches!(failure.error, LaunchError::Fs(_)), "{failure}");
    assert!(f.runner.specs().is_empty());
    assert_eq!(f.state(), GameState::Installed);
}

#[tokio::test]
async fn a_failed_pre_launch_script_restores_the_profile_and_releases_the_game() {
    let f = Fixture::new();
    // An interrupted restore, so there is a notice to carry out of the failure.
    let ctx = ResolveContext {
        env: lapis_saves::HostEnv::new(lapis_domain::Os::Windows, f.path("home")),
        runtime: lapis_domain::Runtime::Native,
        install_dir: f.path("game"),
        prefix: None,
        users: Default::default(),
    };
    let locations = resolve_rules(&ctx, &f.entity().save_paths)
        .unwrap()
        .locations;
    let saves = SaveSession::new(
        &f.store,
        &f.path("data/save-snapshots"),
        f.game,
        "pc",
        locations,
    );
    let id = saves.pre_launch(Utc::now()).unwrap().fingerprint.unwrap();
    f.put("game/save/slot", "since");
    let marker = format!("data/save-snapshots/{}/restore.json", f.game);
    f.put(&marker, &format!(r#"{{"saveId":"{id}","parent":null}}"#));
    f.edit(|g| g.scripts.pre_launch = f.hook("pre"));
    f.runner.set("pre", Behavior::Exit(2));

    let launcher = f.launcher().await;
    let failure = launcher.launch(f.request()).await.unwrap_err();

    assert!(matches!(failure.error, LaunchError::ScriptFailed { .. }));
    assert!(matches!(
        failure.notices.as_slice(),
        [LaunchNotice::ConflictCopy { .. }]
    ));
    assert_eq!(f.runner.started(), ["pre"]);
    assert_eq!(f.read("game/video.ini"), "host video");
    assert_eq!(f.state(), GameState::Installed);

    // So does a game that can't be started.
    f.edit(|g| g.scripts.pre_launch = None);
    f.runner.set("game.exe", Behavior::SpawnError);
    let failure = launcher.launch(f.request()).await.unwrap_err();
    assert!(matches!(failure.error, LaunchError::Io(_)));
    assert_eq!(f.read("game/video.ini"), "host video");
    assert_eq!(f.state(), GameState::Installed);
}

#[tokio::test]
async fn a_timed_out_script_is_killed_and_aborts() {
    let f = Fixture::new();
    f.edit(|g| g.scripts.pre_launch = f.hook("pre"));
    f.runner.set("pre", Behavior::Hang);

    let failure = f.launcher().await.launch(f.request()).await.unwrap_err();

    assert!(matches!(failure.error, LaunchError::ScriptTimedOut { .. }));
    assert_eq!(f.runner.killed(), ["pre"]);
    assert_eq!(f.runner.started(), ["pre"]);
    assert_eq!(f.read("game/video.ini"), "host video");
    assert_eq!(f.state(), GameState::Installed);
}

#[tokio::test]
async fn post_exit_runs_in_order_after_a_crash() {
    let f = Fixture::new();
    f.edit(|g| g.scripts.post_exit = f.hook("post"));
    f.runner.set("post", Behavior::Exit(1));
    // Whether the session had ended, and the config the script saw.
    let seen = Arc::new(Mutex::new(None));
    let (record, store) = (Arc::clone(&seen), Arc::clone(&f.store));
    let (game, config, slot) = (f.game, f.path("game/video.ini"), f.path("game/save/slot"));
    f.runner.on_run("post", move |_| {
        let ended = store.sessions(game).unwrap()[0].ended_at.is_some();
        let live = std::fs::read_to_string(&config).unwrap();
        *record.lock().unwrap() = Some((ended, live));
        std::fs::write(&slot, "edited by the script").unwrap();
    });

    let launcher = f.launcher().await;
    let handle = launcher.launch(f.request()).await.unwrap();
    f.runner.exit(3);
    let summary = handle.wait().await;

    assert_eq!(*seen.lock().unwrap(), Some((true, "tv video".to_owned())));
    assert_eq!(summary.exit_code, Some(3));
    assert_eq!(summary.errors.len(), 1, "{:?}", summary.errors);
    assert_eq!(f.read("game/video.ini"), "host video");
    let snapshots = SnapshotStore::new(&f.path("data/save-snapshots"), f.game);
    let saved = snapshots.load(&summary.save_id.unwrap()).unwrap();
    assert_eq!(
        saved.files[0].blake3,
        lapis_fs::hash_bytes(b"edited by the script")
    );
    assert_eq!(f.state(), GameState::Installed);
}

#[tokio::test]
async fn supervision_survives_a_dropped_caller() {
    let f = Fixture::new();
    let launcher = f.launcher().await;

    // Dropped while pre-launch is still going.
    let launch = launcher.launch(f.request());
    assert!(tokio::time::timeout(Duration::ZERO, launch).await.is_err());
    wait_until(|| !f.runner.specs().is_empty()).await;
    f.runner.exit(0);
    wait_until(|| f.state() == GameState::Installed).await;
    assert_eq!(f.read("game/video.ini"), "host video");
    assert!(f.store.list_open_sessions().unwrap().is_empty());

    // The handle dropped instead.
    drop(launcher.launch(f.request()).await.unwrap());
    wait_until(|| f.state() == GameState::Installed).await;
    assert_eq!(f.store.sessions(f.game).unwrap().len(), 2);
}

#[tokio::test]
async fn a_rom_launches_through_its_emulator_template() {
    let f = Fixture::new();
    f.put("game/roms/Disc (1) {installDir}.cue", "disc");
    f.edit(|g| {
        g.actions.clear();
        g.roms = vec![lapis_domain::RomEntry::new(
            "roms/Disc (1) {installDir}.cue",
            "PSX",
        )];
    });
    let launcher = f.launcher().await;
    let failure = launcher.launch(f.request()).await.unwrap_err();
    assert!(matches!(failure.error, LaunchError::NoEmulator(_)));

    let template = crate::EmulatorTemplate {
        program: "emulator".to_owned(),
        args: vec![
            "--rom={rom}".to_owned(),
            "{romDir}".to_owned(),
            "{x}".to_owned(),
        ],
        ..Default::default()
    };
    f.store
        .set_setting(&crate::emulator_setting_key("psx"), &template)
        .unwrap();
    launcher.launch(f.request()).await.unwrap().wait().await;

    let rom = f.path("game").join("roms/Disc (1) {installDir}.cue");
    let spec = &f.runner.specs()[0];
    assert_eq!(spec.program, "emulator");
    assert_eq!(
        spec.args,
        [
            format!("--rom={}", rom.display()),
            rom.parent().unwrap().display().to_string(),
            "{x}".to_owned()
        ]
    );
}

#[tokio::test]
async fn a_missing_prefix_does_not_block_the_first_run() {
    let f = Fixture::new();
    f.edit(|g| g.actions[0].runtime = lapis_domain::Runtime::Wine);
    let (launcher, _) = f.open_on(lapis_domain::Os::Linux).await;
    let mut request = f.request();
    request.compat = Some(crate::Compat {
        program: "wine".to_owned(),
        args: Vec::new(),
        env: Default::default(),
        prefix: lapis_domain::PrefixTarget::new(f.path("prefix"), "me"),
    });

    let handle = launcher.launch(request).await.unwrap();

    assert_eq!(handle.notices, [LaunchNotice::PrefixNotInitialised]);
    assert_eq!(f.read("game/video.ini"), "host video");
    let summary = handle.wait().await;
    assert_eq!(summary.errors, Vec::<String>::new());
    assert_eq!(f.state(), GameState::Installed);
}
