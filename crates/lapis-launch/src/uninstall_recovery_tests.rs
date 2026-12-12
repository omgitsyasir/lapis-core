use std::fs;
use std::path::PathBuf;

use lapis_domain::{
    GameState, KeptReason, Os, SavePathRule, UninstallCategory, UninstallItem, UninstallOptions,
};

use crate::LaunchError;
use crate::test_support::Fixture;
use crate::uninstall::tests::{all, link, only};
use crate::uninstall::{Doomed, Journal, Phase};
use crate::uninstall_guard::Spot;
use crate::uninstall_items::listed_once;
use lapis_store::StoreError;

fn options() -> UninstallOptions {
    UninstallOptions {
        files: true,
        ..Default::default()
    }
}

fn doomed(category: UninstallCategory, path: PathBuf, folder: bool) -> Doomed {
    Doomed {
        item: UninstallItem {
            category,
            path,
            folder,
            bytes: 0,
        },
        blake3: None,
    }
}

fn journaled(f: &Fixture, phase: Phase, items: Vec<Doomed>) {
    let journal = Journal {
        phase,
        options: options(),
        items,
    };
    f.store.claim_uninstall(f.game, &journal).unwrap();
}

fn claims(f: &Fixture) -> usize {
    f.store.uninstalls::<serde_json::Value>().unwrap().len()
}

#[tokio::test]
async fn an_uninstall_that_had_deleted_nothing_is_dropped() {
    let f = Fixture::new();
    journaled(&f, Phase::Preparing, Vec::new());

    let (_launcher, report) = f.open_on(Os::Windows).await;

    assert_eq!(report.cancelled_uninstalls, [f.game]);
    assert!(report.finished_uninstalls.is_empty() && report.failed.is_empty());
    assert_eq!(claims(&f), 0);
    assert_eq!(f.read("game/game.exe"), "MZ");
    assert_eq!(f.state(), GameState::Installed);
}

#[tokio::test]
async fn an_uninstall_that_was_deleting_is_finished() {
    let f = Fixture::new();
    f.put("data/media/gone", "x");
    let mut changed = doomed(UninstallCategory::Saves, f.path("game.sav"), false);
    changed.blake3 = Some("0".repeat(64));
    f.put("game.sav", "written since");
    let media = f.path(&format!("data/media/{}", f.game));
    let items = vec![
        doomed(UninstallCategory::Files, f.path("game"), true),
        changed,
        doomed(UninstallCategory::Media, media, true),
    ];
    journaled(&f, Phase::Deleting, items);
    fs::remove_file(f.path("game/game.exe")).unwrap();

    let (_launcher, report) = f.open_on(Os::Windows).await;

    assert_eq!(report.finished_uninstalls, [f.game]);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(claims(&f), 0);
    assert!(!f.path("game").exists());
    assert_eq!(f.read("game.sav"), "written since");
    assert_eq!(f.state(), GameState::Catalog);
    assert_eq!(f.entity().install_dir, None);
}

#[tokio::test]
async fn a_recovery_checks_the_folders_again() {
    let f = Fixture::new();
    f.put("home/note", "mine");
    let items = vec![doomed(UninstallCategory::Files, f.path("home"), true)];
    journaled(&f, Phase::Deleting, items);

    let (_launcher, report) = f.open_on(Os::Windows).await;

    assert!(report.finished_uninstalls.is_empty());
    assert_eq!(report.failed[0].game_id, Some(f.game));
    assert_eq!(claims(&f), 0);
    assert_eq!(f.read("home/note"), "mine");
    assert_eq!(f.state(), GameState::Broken);
}

/// Keeps a file from being deleted while it is held.
#[cfg(windows)]
fn block(path: PathBuf) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;

    fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .unwrap()
}

#[cfg(unix)]
struct Blocked(PathBuf);

#[cfg(unix)]
impl Drop for Blocked {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

#[cfg(unix)]
fn block(path: PathBuf) -> Blocked {
    use std::os::unix::fs::PermissionsExt;

    let folder = path.parent().unwrap().to_path_buf();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();
    Blocked(folder)
}

#[tokio::test]
async fn a_failed_deletion_leaves_a_broken_game_that_can_be_retried() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    let held = block(f.path("game/game.exe"));

    let failed = launcher.uninstall(f.game, options()).await;

    assert!(
        matches!(
            failed,
            Err(LaunchError::Uninstall {
                code: "uninstall.incomplete",
                ..
            })
        ),
        "{failed:?}"
    );
    assert_eq!(claims(&f), 0);
    assert_eq!(f.state(), GameState::Broken);
    let detail = f.entity().state_detail.unwrap();
    assert!(detail.starts_with("uninstall incomplete: "), "{detail}");
    drop(held);

    launcher.uninstall(f.game, options()).await.unwrap();

    assert!(!f.path("game").exists());
    assert_eq!(f.state(), GameState::Catalog);
}

#[tokio::test]
async fn a_failure_after_the_install_folder_went_leaves_a_broken_game() {
    let f = Fixture::new();
    let poster = format!("data/media/{}/poster.jpg", f.game);
    f.put(&poster, "poster");
    let launcher = f.launcher().await;
    let held = block(f.path(&poster));
    let both = only(|o| {
        o.files = true;
        o.media = true;
    });

    let failed = launcher.uninstall(f.game, both.clone()).await;

    assert!(
        matches!(
            failed,
            Err(LaunchError::Uninstall {
                code: "uninstall.incomplete",
                ..
            })
        ),
        "{failed:?}"
    );
    assert!(!f.path("game").exists());
    assert_eq!(claims(&f), 0);
    assert_eq!(f.state(), GameState::Broken);
    drop(held);

    launcher.uninstall(f.game, both).await.unwrap();

    assert!(!f.path(&poster).exists());
    assert_eq!(f.state(), GameState::Catalog);
}

/// Names that differ in case may be two folders, so neither stands for the other.
#[test]
fn only_the_exact_name_covers_what_is_inside() {
    let dir = tempfile::tempdir().unwrap();
    let cache = UninstallCategory::Caches;
    let items = vec![
        doomed(UninstallCategory::Files, dir.path().join("Foo"), true),
        doomed(cache, dir.path().join("foo/cache"), true),
        doomed(cache, dir.path().join("Foo/logs"), true),
    ];
    let spots: Vec<Spot> = items.iter().map(|d| Spot::of(&d.item.path)).collect();

    let (listed, kept) = listed_once(items.clone(), Vec::new(), &spots);

    let paths: Vec<PathBuf> = listed.into_iter().map(|d| d.item.path).collect();
    assert_eq!(
        paths,
        [items[0].item.path.clone(), items[1].item.path.clone()]
    );
    assert!(kept.is_empty());
    assert!(spots[0].holds(&spots[1]));
}

#[tokio::test]
async fn what_is_reached_through_a_link_in_the_install_folder_is_kept() {
    let f = Fixture::new();
    f.put("elsewhere/sub/slot", "mine");
    link(&f.path("elsewhere"), &f.path("game/link"));
    f.edit(|g| g.save_paths = vec![SavePathRule::file("{InstallDir}/link/sub", vec![])]);
    let launcher = f.launcher().await;
    let both = only(|o| {
        o.files = true;
        o.saves = true;
    });
    let plan = launcher.uninstall_plan(f.game, both.clone()).await.unwrap();

    let report = launcher.uninstall(f.game, both).await.unwrap();

    assert_eq!(report.removed, plan.items);
    assert_eq!(report.kept, plan.kept);
    let through = |p: &str| p.ends_with("slot");
    let listed = |i: &UninstallItem| through(&i.path.to_string_lossy());
    assert!(!report.removed.iter().any(listed), "{:?}", report.removed);
    assert!(
        report
            .kept
            .iter()
            .any(|k| k.reason == KeptReason::Link && through(&k.path)),
        "{:?}",
        report.kept
    );
    assert!(!f.path("game").exists());
    assert_eq!(f.read("elsewhere/sub/slot"), "mine");
}

#[tokio::test]
async fn read_only_files_go_too() {
    let f = Fixture::new();
    for file in ["game/game.exe", "game/save/slot"] {
        let path = f.path(file);
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();
    }
    let launcher = f.launcher().await;

    launcher
        .uninstall(f.game, only(|o| o.saves = true))
        .await
        .unwrap();
    launcher
        .uninstall(f.game, only(|o| o.files = true))
        .await
        .unwrap();

    assert!(!f.path("game").exists());
}

#[tokio::test]
async fn a_running_game_is_refused_and_a_claimed_one_is_busy() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    let handle = launcher.launch(f.request()).await.unwrap();

    let run = launcher.uninstall(f.game, all()).await;

    assert!(
        matches!(run, Err(LaunchError::Store(StoreError::AlreadyRunning(_)))),
        "{run:?}"
    );
    f.runner.exit(0);
    handle.wait().await;
    f.store.claim_uninstall(f.game, &"held").unwrap();
    let busy = |e: &LaunchError| matches!(e, LaunchError::Store(StoreError::Busy(_)));
    assert!(busy(&launcher.launch(f.request()).await.unwrap_err().error));
    assert!(busy(
        &launcher.snapshot_saves(f.request()).await.unwrap_err()
    ));
    assert!(busy(
        &launcher
            .restore_saves(f.request(), "any")
            .await
            .unwrap_err()
    ));
    assert!(busy(&launcher.uninstall(f.game, all()).await.unwrap_err()));
}
