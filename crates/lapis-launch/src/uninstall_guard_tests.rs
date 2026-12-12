use std::fs;

use lapis_domain::{
    CanonicalId, GameEntity, GameState, InstallOrigin, KeptReason, Os, PrefixTarget, Runtime,
    SavePathRule, UninstallOptions, cache_paths_key,
};
use lapis_saves::HostEnv;
use lapis_store::Store;

use super::*;
use crate::GameLauncher;
use crate::test_support::Fixture;
use crate::uninstall::tests::{furnished, link, listing, only};

#[test]
fn a_path_holds_itself_and_what_is_inside() {
    let dir = tempfile::tempdir().unwrap();
    let spot = |p: &str| Spot::of(&dir.path().join(p));

    assert!(spot("a").holds(&spot("a")));
    assert!(spot("a").holds(&spot("A/b")));
    assert!(!spot("a").holds(&spot("ab")));
    assert!(!spot("a/b").holds(&spot("a")));
    assert!(is_plain_absolute(dir.path()));
    assert!(!is_plain_absolute(&dir.path().join("..")));
    assert!(!is_plain_absolute(Path::new("a/b")));
}

#[test]
fn only_a_games_own_folder_passes() {
    let dir = tempfile::tempdir().unwrap();
    let path = |p: &str| dir.path().join(p);
    for folder in ["home", "data", "games/other", "prefix/drive_c/users/me"] {
        fs::create_dir_all(path(folder)).unwrap();
    }
    let store = Store::open_in_memory().unwrap();
    let mut other = GameEntity::new(CanonicalId::steam(71), "Other");
    other.install_dir = Some(path("games/other"));
    store.upsert_game(&other).unwrap();
    let host = HostEnv::new(Os::Windows, path("home"));
    let data = path("data");
    let disk = Disk {
        store: &store,
        host: &host,
        data_dir: &data,
    };
    let game = Uuid::new_v4();
    let prefix = PrefixTarget::new(path("prefix"), "me");
    let missing = PrefixTarget::new(path("nowhere"), "me");

    disk.check(game, None, &path("games/mine")).unwrap();
    disk.check(game, Some(&missing), &path("games/mine"))
        .unwrap();
    for refused in ["home", "data", "data/media", "games", "games/other/inside"] {
        assert!(disk.check(game, None, &path(refused)).is_err(), "{refused}");
    }
    let inside = path("prefix/drive_c/users/me");
    assert!(disk.check(game, Some(&prefix), &inside).is_err());
    assert!(disk.check(game, None, Path::new("relative")).is_err());
}

/// Both calls fail with `code`, nothing is deleted and no claim is left.
async fn assert_refused(
    f: &Fixture,
    launcher: &GameLauncher,
    options: UninstallOptions,
    code: &str,
) {
    let before = listing(f.dir.path());
    let planned = launcher.uninstall_plan(f.game, options.clone()).await;
    let run = launcher.uninstall(f.game, options).await;
    for error in [planned.map(drop).unwrap_err(), run.map(drop).unwrap_err()] {
        assert!(
            matches!(&error, LaunchError::Uninstall { code: c, .. } if *c == code),
            "{code}: {error:?}"
        );
    }
    assert_eq!(listing(f.dir.path()), before, "{code}");
    assert!(
        f.store
            .uninstalls::<serde_json::Value>()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn an_added_folder_survives_until_allowed() {
    for bits in 0..128u8 {
        let (f, cache) = furnished();
        f.edit(|g| g.install_origin = InstallOrigin::Adopted);
        f.put("game/shaders/a", "a");
        let on = |bit: u8| bits & (1 << bit) != 0;
        let options = UninstallOptions {
            files: on(0),
            saves: on(1),
            config_profiles: on(2),
            caches: on(3),
            snapshots: on(4),
            media: on(5),
            remove_record: on(6),
            extra_cache_dirs: vec![cache, f.path("game/shaders")],
            ..Default::default()
        };
        let before = listing(&f.path("game"));
        let launcher = f.launcher().await;

        let run = launcher.uninstall(f.game, options.clone()).await;

        assert_eq!(listing(&f.path("game")), before, "{options:?}");
        let inside = options.files || options.saves || options.caches;
        assert_eq!(run.is_err(), inside, "{options:?} {run:?}");
    }

    let f = Fixture::new();
    f.edit(|g| g.install_origin = InstallOrigin::Adopted);
    let launcher = f.launcher().await;
    assert_refused(
        &f,
        &launcher,
        only(|o| o.files = true),
        "uninstall.adoptedInstall",
    )
    .await;
    let allowed = only(|o| {
        o.files = true;
        o.allow_adopted = true;
    });

    launcher.uninstall(f.game, allowed).await.unwrap();

    assert!(!f.path("game").exists());
    assert_eq!(f.state(), GameState::Catalog);
    assert_eq!(f.entity().install_origin, InstallOrigin::Transfer);
}

#[tokio::test]
async fn an_install_folder_that_is_not_the_games_own_is_refused() {
    let files = || only(|o| o.files = true);
    for case in ["root", "home", "data", "linked", "other"] {
        let f = Fixture::new();
        f.put("home/note", "mine");
        let folder = match case {
            "root" => f.dir.path().ancestors().last().unwrap().to_path_buf(),
            "home" => f.path("home"),
            "data" => f.path("data"),
            "linked" => {
                link(&f.path("game"), &f.path("linked"));
                f.path("linked")
            }
            _ => {
                let mut other =
                    lapis_domain::GameEntity::new(lapis_domain::CanonicalId::steam(71), "Other");
                other.install_dir = Some(f.path("game/save"));
                f.store.upsert_game(&other).unwrap();
                f.path("game")
            }
        };
        f.edit(|g| {
            g.install_dir = Some(folder);
            g.save_paths = Vec::new();
        });
        let launcher = f.launcher().await;

        assert_refused(&f, &launcher, files(), "uninstall.unsafePath").await;
    }
}

#[tokio::test]
async fn broad_caches_are_refused() {
    let f = Fixture::new();
    f.put("home/AppData/Roaming/note", "mine");
    let launcher = f.launcher().await;
    for dir in [
        f.path("home"),
        f.dir.path().to_path_buf(),
        "relative".into(),
    ] {
        let options = only(|o| {
            o.caches = true;
            o.extra_cache_dirs = vec![dir];
        });
        assert_refused(&f, &launcher, options, "uninstall.unsafePath").await;
    }
    for path in ["%APPDATA%", "{InstallDir}"] {
        f.store
            .set_setting(
                &cache_paths_key(f.game),
                &vec![SavePathRule::file(path, vec![])],
            )
            .unwrap();
        assert_refused(
            &f,
            &launcher,
            only(|o| o.caches = true),
            "uninstall.unsafePath",
        )
        .await;
    }
}

#[tokio::test]
async fn saves_that_are_to_stay_are_never_lost() {
    let f = Fixture::new();
    let launcher = f.launcher().await;
    let history_too = only(|o| {
        o.files = true;
        o.snapshots = true;
    });
    assert_refused(&f, &launcher, history_too, "uninstall.savesWouldBeLost").await;

    let as_cache = only(|o| {
        o.caches = true;
        o.extra_cache_dirs = vec![f.path("game/save")];
    });
    assert_refused(&f, &launcher, as_cache, "uninstall.unsafePath").await;

    f.put(
        &format!("data/save-snapshots/{}/restore.json", f.game),
        "{}",
    );
    let history = only(|o| o.snapshots = true);
    assert_refused(&f, &launcher, history, "saves.restorePending").await;

    f.edit(|g| g.save_paths = vec![SavePathRule::file("{InstallDir}/save*", vec![])]);
    let files = only(|o| o.files = true);
    assert_refused(&f, &launcher, files, "uninstall.savesUnresolved").await;
}

#[tokio::test]
async fn a_wine_game_needs_its_prefix() {
    let f = Fixture::new();
    f.edit(|g| g.actions[0].runtime = Runtime::Wine);
    let (launcher, _) = f.open_on(Os::Linux).await;

    let run = launcher.uninstall(f.game, only(|o| o.files = true)).await;

    assert!(matches!(run, Err(LaunchError::RunnerRequired)), "{run:?}");
    assert!(f.path("game/save/slot").exists());
    assert!(
        f.store
            .uninstalls::<serde_json::Value>()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn caches_reached_through_a_link_are_judged_by_where_they_are() {
    // The install folder, the cache rule that reaches it, and what that rule is refused as.
    let cases = [
        ("games/lib/game", "alias/lib", "uninstall.unsafePath"),
        ("alias/lib/game", "games/lib", "uninstall.unsafePath"),
        (
            "games/lib/game",
            "alias/lib/game/shaders",
            "uninstall.adoptedInstall",
        ),
    ];
    for (install, cache, code) in cases {
        let f = Fixture::new();
        f.put("games/lib/game/shaders/a", "a");
        link(&f.path("games"), &f.path("alias"));
        f.edit(|g| {
            g.install_dir = Some(f.path(install));
            g.install_origin = InstallOrigin::Adopted;
            g.save_paths = Vec::new();
        });
        let launcher = f.launcher().await;
        let into = code == "uninstall.adoptedInstall";
        for include in [Vec::new(), vec!["*".to_owned()]] {
            let mut rule = SavePathRule::file(f.path(cache).to_string_lossy(), vec![]);
            rule.include = include;
            f.store
                .set_setting(&cache_paths_key(f.game), &vec![rule])
                .unwrap();
            // A parent of the folder is refused whether or not the folder itself goes.
            for files in [false, true].into_iter().filter(|files| !(into && *files)) {
                let options = only(|o| {
                    o.caches = true;
                    o.files = files;
                    o.allow_adopted = files;
                });
                assert_refused(&f, &launcher, options, code).await;
            }
        }
    }
}

#[tokio::test]
async fn a_link_goes_or_stays_without_its_target() {
    let f = Fixture::new();
    f.put("elsewhere/mine", "mine");
    link(&f.path("elsewhere"), &f.path("game/inside"));
    link(&f.path("elsewhere"), &f.path("cachelink"));
    let launcher = f.launcher().await;
    let options = only(|o| {
        o.files = true;
        o.caches = true;
        o.extra_cache_dirs = vec![f.path("cachelink")];
    });

    let report = launcher.uninstall(f.game, options).await.unwrap();

    assert_eq!(report.kept[0].reason, KeptReason::Link);
    assert!(!f.path("game").exists());
    assert_eq!(f.read("elsewhere/mine"), "mine");
}
