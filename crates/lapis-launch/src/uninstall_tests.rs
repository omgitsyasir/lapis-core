use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::{
    ArtworkImage, ArtworkKind, GameSource, GameSourceKind, GameState, KeptReason, SavePathRule,
    UninstallCategory, UninstallOptions, cache_paths_key, overlay_bindings_key,
};

use crate::test_support::Fixture;

pub(crate) fn all() -> UninstallOptions {
    UninstallOptions {
        files: true,
        saves: true,
        config_profiles: true,
        caches: true,
        snapshots: true,
        media: true,
        remove_record: true,
        ..Default::default()
    }
}

pub(crate) fn only(change: impl FnOnce(&mut UninstallOptions)) -> UninstallOptions {
    let mut options = UninstallOptions::default();
    change(&mut options);
    options
}

/// A fixture with media, a stored save history and a cache folder outside the game.
pub(crate) fn furnished() -> (Fixture, PathBuf) {
    let f = Fixture::new();
    f.put(&format!("data/media/{}/poster.jpg", f.game), "poster");
    f.put(&format!("data/save-snapshots/{}/blobs/old", f.game), "old");
    f.put("cache/shader", "shader");
    f.put("elsewhere/mine", "mine");
    let cache = f.path("cache");
    (f, cache)
}

/// Every file and link below `dir`, without following links.
pub(crate) fn listing(dir: &Path) -> BTreeSet<PathBuf> {
    let mut found = BTreeSet::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                pending.push(entry.path());
            } else if entry.file_name() != "engine.lock" {
                found.insert(entry.path());
            }
        }
    }
    found
}

/// A directory link: a symlink on Unix, a junction on Windows.
pub(crate) fn link(target: &Path, at: &Path) {
    // `mklink` reads a `/` as the start of a switch.
    let target: PathBuf = target.components().collect();
    let at: PathBuf = at.components().collect();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &at).unwrap();
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&at)
            .arg(&target)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
}

#[tokio::test]
async fn the_plan_changes_nothing_and_the_run_removes_what_it_said() {
    let cases: [fn(&mut UninstallOptions); 8] = [
        |o| o.files = true,
        |o| o.saves = true,
        |o| o.config_profiles = true,
        |o| o.caches = true,
        |o| o.snapshots = true,
        |o| o.media = true,
        |o| o.remove_record = true,
        |o| *o = all(),
    ];
    for case in cases {
        let (f, cache) = furnished();
        let mut options = only(case);
        options.extra_cache_dirs = vec![cache];
        let launcher = f.launcher().await;
        let (before, record) = (listing(f.dir.path()), f.entity());

        let plan = launcher
            .uninstall_plan(f.game, options.clone())
            .await
            .unwrap();

        assert_eq!(listing(f.dir.path()), before, "{options:?}");
        assert_eq!(f.entity(), record);
        assert!(f.store.save_history(f.game, 9).unwrap().is_empty());

        let report = launcher.uninstall(f.game, options.clone()).await.unwrap();

        assert_eq!(report.removed, plan.items, "{options:?}");
        assert_eq!(report.kept, plan.kept);
        assert_eq!(report.safety_save_id.is_some(), plan.safety_snapshot);
        assert_eq!(report.record_removed, options.remove_record);
        for item in &report.removed {
            assert!(!item.path.exists(), "{}", item.path.display());
        }
        let after = listing(f.dir.path());
        for gone in before.difference(&after) {
            let listed = report.removed.iter().any(|i| gone.starts_with(&i.path));
            assert!(listed, "{} was not listed", gone.display());
        }
        match f.store.game(f.game).unwrap() {
            Some(game) => assert_eq!(Some(game.state), plan.state_after),
            None => assert!(options.remove_record && plan.state_after.is_none()),
        }
        assert!(
            f.store
                .uninstalls::<serde_json::Value>()
                .unwrap()
                .is_empty()
        );
    }
}

#[tokio::test]
async fn a_kept_record_says_the_files_are_gone_and_keeps_the_rest() {
    for offered in [false, true] {
        let f = Fixture::new();
        let folder = f.path("game").to_string_lossy().into_owned();
        f.edit(|g| {
            g.sources = vec![GameSource::new(GameSourceKind::Local, "local", folder)];
            if offered {
                let server = GameSource::new(GameSourceKind::Server, "lapis-server", "70");
                g.sources.push(server);
            }
            g.install_size_bytes = Some(2);
            let mut poster = ArtworkImage::new(ArtworkKind::Poster);
            poster.local_path = Some("p.jpg".into());
            let mut hero = ArtworkImage::new(ArtworkKind::Hero);
            hero.local_path = Some("h.jpg".into());
            hero.remote_url = Some("https://example.invalid/h.jpg".into());
            g.artwork.images = vec![poster, hero];
        });
        let session = f
            .store
            .start_session(f.game, "pc", chrono::Utc::now())
            .unwrap();
        f.store.end_session(session.id, chrono::Utc::now()).unwrap();
        let launcher = f.launcher().await;
        let options = only(|o| {
            o.files = true;
            o.media = true;
        });

        launcher.uninstall(f.game, options).await.unwrap();

        let game = f.entity();
        let expected = match offered {
            true => GameState::Available,
            false => GameState::Catalog,
        };
        assert_eq!(game.state, expected);
        assert_eq!(game.install_dir, None);
        assert_eq!(game.install_size_bytes, None);
        assert_eq!(game.sources.len(), usize::from(offered));
        assert_eq!(game.artwork.images.len(), 1);
        assert_eq!(game.artwork.images[0].local_path, None);
        assert_eq!(game.playtime.session_count(), 1);
        assert_eq!(game.config_profiles.len(), 1);
    }
}

#[tokio::test]
async fn removing_the_record_removes_its_settings() {
    let f = Fixture::new();
    f.store
        .set_setting(&cache_paths_key(f.game), &Vec::new())
        .unwrap();
    f.store
        .set_setting(&overlay_bindings_key(f.game), &Vec::new())
        .unwrap();
    let run = lapis_domain::SettingKey::<Vec<u8>>::scoped(&lapis_domain::RUN_RECORD_PREFIX, f.game);
    f.store.set_setting(&run, &Vec::new()).unwrap();
    f.store
        .set_setting(&crate::suspend::journal_key(f.game), &Vec::new())
        .unwrap();
    let launcher = f.launcher().await;

    launcher
        .uninstall(f.game, only(|o| o.remove_record = true))
        .await
        .unwrap();

    assert!(f.store.game(f.game).unwrap().is_none());
    let keys = f.store.all_setting_keys().unwrap();
    assert!(keys.iter().all(|key| key == "engine.deviceId"), "{keys:?}");
    assert_eq!(f.read("game/game.exe"), "MZ");
}

#[tokio::test]
async fn saves_are_recorded_before_they_go_and_come_back() {
    let f = Fixture::new();
    f.edit(|g| {
        let mut rule = SavePathRule::file("{InstallDir}/save", vec![]);
        rule.include = vec!["slot*".into()];
        g.save_paths = vec![rule];
    });
    f.put("game/save/readme", "not a save");
    let launcher = f.launcher().await;

    let report = launcher
        .uninstall(f.game, only(|o| o.saves = true))
        .await
        .unwrap();

    let id = report.safety_save_id.unwrap();
    assert!(f.store.save_entry(f.game, &id).unwrap().is_some());
    assert!(!f.path("game/save/slot").exists());
    assert_eq!(f.read("game/save/readme"), "not a save");
    assert_eq!(f.state(), GameState::Installed);
    launcher.restore_saves(f.request(), &id).await.unwrap();
    assert_eq!(f.read("game/save/slot"), "before");
}

#[tokio::test]
async fn saves_inside_the_install_are_recorded_before_the_folder_goes() {
    let f = Fixture::new();
    let launcher = f.launcher().await;

    let report = launcher
        .uninstall(f.game, only(|o| o.files = true))
        .await
        .unwrap();

    let id = report.safety_save_id.unwrap();
    assert!(!f.path("game").exists());
    f.edit(|g| {
        g.state = GameState::Installed;
        g.install_dir = Some(f.path("game"));
    });
    f.put("game/game.exe", "MZ");
    launcher.restore_saves(f.request(), &id).await.unwrap();
    assert_eq!(f.read("game/save/slot"), "before");
}

#[tokio::test]
async fn saves_in_shared_folders_stay() {
    let f = Fixture::new();
    f.put("home/Documents/game.sav", "shared");
    f.put("home/Documents/letter", "mine");
    f.edit(|g| {
        let mut rule = SavePathRule::file("%USERPROFILE%/Documents", vec![]);
        rule.include = vec!["*.sav".into()];
        g.save_paths = vec![rule];
    });
    let launcher = f.launcher().await;

    let report = launcher
        .uninstall(f.game, only(|o| o.saves = true))
        .await
        .unwrap();

    assert!(report.removed.is_empty());
    assert_eq!(report.kept[0].reason, KeptReason::SharedFolder);
    assert_eq!(f.read("home/Documents/game.sav"), "shared");
}

#[tokio::test]
async fn cache_paths_go_only_with_caches() {
    let f = Fixture::new();
    f.put("game/shaders/a.bin", "a");
    f.put("game/shaders/keep.txt", "keep");
    f.put("home/AppData/Local/Game/log", "log");
    let mut shaders = SavePathRule::file("{InstallDir}/shaders", vec![]);
    shaders.include = vec!["*.bin".into()];
    let logs = SavePathRule::file("%LOCALAPPDATA%/Game", vec![]);
    f.store
        .set_setting(&cache_paths_key(f.game), &vec![shaders, logs])
        .unwrap();
    let launcher = f.launcher().await;

    let other = only(|o| o.media = true);
    launcher.uninstall(f.game, other).await.unwrap();
    assert_eq!(f.read("game/shaders/a.bin"), "a");

    let report = launcher
        .uninstall(f.game, only(|o| o.caches = true))
        .await
        .unwrap();

    assert!(!f.path("game/shaders/a.bin").exists());
    assert!(!f.path("home/AppData/Local/Game").exists());
    assert_eq!(f.read("game/shaders/keep.txt"), "keep");
    let caches = |i: &lapis_domain::UninstallItem| i.category == UninstallCategory::Caches;
    assert!(report.removed.iter().all(caches));
    assert_eq!(report.safety_save_id, None);
}
