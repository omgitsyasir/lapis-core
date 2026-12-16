//! The config profile and an overlay on the same file: the config is restored only once the
//! overlay is off, however the run ends.

use lapis_domain::{Os, Runtime, TreeHash};
use lapis_saves::{HostEnv, ResolveContext, StoreUsers};

use super::*;
use crate::GameLauncher;

const BACKUP: &str = "game/.lapis-vanilla/files/video.ini";

/// The overlay is still on the profile's file, and the profile's copy is as it was.
fn assert_deferred(f: &Fixture) {
    assert_eq!(f.read("game/video.ini"), "emulator video");
    assert_eq!(f.read(&f.stored_config()), "tv video");
    assert!(marked(f));
}

fn assert_restored(f: &Fixture, before: &TreeHash) {
    assert_clean(f, before);
    assert_eq!(f.read(&f.stored_config()), "tv video");
}

/// Repairs the backup, so that the next `open` can take the overlay off.
async fn repair_and_reopen(f: &Fixture, launcher: GameLauncher, before: &TreeHash) {
    f.put(BACKUP, "tv video");
    launcher.shutdown().await;
    let (_launcher, report) = f.open_on(Os::Windows).await;
    assert_eq!(report.stripped_overlays, [f.game]);
    assert_eq!(report.restored_profiles, [f.game]);
    assert_restored(f, before);
}

/// [`interrupted`], with the config profile swapped in before the overlay.
fn interrupted_with_profile(f: &Fixture, pid: u32) {
    let context = ResolveContext {
        env: HostEnv::new(Os::Windows, f.path("home")),
        runtime: Runtime::Native,
        install_dir: f.path("game"),
        prefix: None,
        users: StoreUsers::default(),
    };
    let profile = &f.entity().config_profiles[0];
    lapis_saves::apply_profile(&context, &f.path("data"), f.game, profile).unwrap();
    interrupted(f, pid);
}

#[tokio::test]
async fn a_strip_that_fails_after_the_exit_keeps_the_config_swapped() {
    let f = Fixture::new();
    let before = tree(&f);
    bind(&f, &[binding("pack")]);
    let launcher = f.launcher().await;
    let handle = launcher.launch(f.request()).await.unwrap();
    f.put(BACKUP, "damaged");

    f.runner.exit(0);
    let summary = handle.wait().await;

    let said = |start: &str| summary.errors.iter().any(|e| e.starts_with(start));
    assert!(said("overlay: ") && said("config profile: not restored"));
    assert_eq!(f.state(), GameState::Installed);
    assert_deferred(&f);

    assert!(launcher.snapshot_saves(f.request()).await.is_err());
    assert_eq!(f.state(), GameState::Installed);
    assert_deferred(&f);

    repair_and_reopen(&f, launcher, &before).await;
}

#[tokio::test]
async fn a_strip_that_fails_after_a_failed_launch_keeps_the_config_swapped() {
    let f = Fixture::new();
    let before = tree(&f);
    bind(&f, &[binding("pack")]);
    f.edit(|g| g.scripts.pre_launch = f.hook("pre"));
    let backup = f.path(BACKUP);
    f.runner.on_run("pre", move |_| {
        fs::write(&backup, "damaged").unwrap();
    });
    f.runner.set("pre", Behavior::Exit(1));
    let launcher = f.launcher().await;

    launcher.launch(f.request()).await.unwrap_err();

    assert_eq!(f.state(), GameState::Installed);
    assert_deferred(&f);
    repair_and_reopen(&f, launcher, &before).await;
}

#[tokio::test]
async fn recovery_restores_the_config_only_once_the_overlay_is_off() {
    let f = Fixture::new();
    let before = tree(&f);
    interrupted_with_profile(&f, u32::MAX - 7);
    f.put(BACKUP, "damaged");

    let (launcher, report) = f.open_on(Os::Windows).await;

    assert!(report.stripped_overlays.is_empty() && report.restored_profiles.is_empty());
    assert!(report.failed.iter().any(|x| x.game_id == Some(f.game)));
    assert!(report.still_running.is_empty());
    assert_deferred(&f);
    repair_and_reopen(&f, launcher, &before).await;
}

#[tokio::test]
async fn recovery_takes_the_overlay_off_before_the_config() {
    let f = Fixture::new();
    let before = tree(&f);
    interrupted_with_profile(&f, u32::MAX - 7);

    let (_launcher, report) = f.open_on(Os::Windows).await;

    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_restored(&f, &before);
}

#[tokio::test]
async fn forgetting_with_a_strip_that_fails_keeps_the_config_swapped() {
    let f = Fixture::new();
    let before = tree(&f);
    interrupted_with_profile(&f, std::process::id());
    let (launcher, _report) = f.open_on(Os::Windows).await;
    f.put(BACKUP, "damaged");

    launcher.forget_run(f.game).await.unwrap();

    assert_eq!(f.state(), GameState::Installed);
    assert_deferred(&f);
    repair_and_reopen(&f, launcher, &before).await;
}

#[tokio::test]
async fn a_game_whose_overlay_cannot_be_stripped_can_still_be_uninstalled() {
    let f = Fixture::new();
    bind(&f, &[binding("pack")]);
    let launcher = f.launcher().await;
    let handle = launcher.launch(f.request()).await.unwrap();
    f.put(BACKUP, "damaged");
    f.runner.exit(0);
    handle.wait().await;
    assert!(marked(&f));
    let options = lapis_domain::UninstallOptions {
        files: true,
        ..Default::default()
    };

    launcher.uninstall(f.game, options).await.unwrap();

    assert!(!f.path("game").exists());
    assert!(!marked(&f));
    assert!(
        f.store
            .setting_keys(&lapis_domain::OVERLAY_BINDINGS_PREFIX, &f.game.to_string())
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_game_renamed_while_overlaid_is_stripped_where_it_is_now() {
    let f = Fixture::new();
    interrupted(&f, u32::MAX - 7);
    fs::rename(f.path("game"), f.path("renamed")).unwrap();
    f.edit(|g| g.install_dir = Some(f.path("renamed")));

    let (_launcher, report) = f.open_on(Os::Windows).await;

    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(report.stripped_overlays, [f.game]);
    assert_eq!(f.read("renamed/video.ini"), "host video");
    assert_eq!(f.read("renamed/save/slot"), "before");
    assert!(!f.path("renamed/added/new.txt").exists());
    assert!(!marked(&f));
}
