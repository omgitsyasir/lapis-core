use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::{Os, Runtime, SavePathRule};

use crate::{HostEnv, ResolveContext, StoreUsers, is_shared_folder, resolve_rules};

/// A directory link: a symlink on Unix, a junction on Windows.
fn link(target: &Path, at: &Path) {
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

#[test]
fn a_shared_folder_is_broad_by_any_name() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    fs::create_dir_all(home.join("Documents/Game")).unwrap();
    link(&home.join("Documents"), &home.join("Alias"));

    let mut shared = vec!["Alias"];
    if cfg!(windows) {
        shared.push("Documents::$INDEX_ALLOCATION");
        // Not every volume makes short names.
        if home.join("DOCUME~1").is_dir() {
            shared.push("DOCUME~1");
        }
    }
    let own = ["Alias/Game", "Documents/Game"];
    let rules: Vec<SavePathRule> = shared
        .iter()
        .chain(&own)
        .map(|p| SavePathRule::file(format!("%USERPROFILE%/{p}"), vec![]))
        .collect();
    let env = HostEnv::new(Os::Windows, home.clone());
    let context = ResolveContext {
        env: env.clone(),
        runtime: Runtime::Native,
        install_dir: dir.path().join("install"),
        prefix: None,
        users: StoreUsers::default(),
    };

    let found = resolve_rules(&context, &rules).unwrap();

    assert_eq!(found.locations.len(), rules.len(), "{found:?}");
    let broad: Vec<bool> = found.locations.iter().map(|l| l.broad).collect();
    let expected: Vec<bool> = (0..rules.len()).map(|i| i < shared.len()).collect();
    assert_eq!(broad, expected, "{found:?}");
    for name in &shared {
        assert!(
            is_shared_folder(&env, None, &home.join(name)).unwrap(),
            "{name}"
        );
    }
    for name in own {
        assert!(
            !is_shared_folder(&env, None, &home.join(name)).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn media_and_cloud_folders_are_shared_and_a_game_folder_in_them_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let moved = dir.path().join("moved");
    let env = [
        "PICTURES",
        "VIDEOS",
        "MUSIC",
        "XDG_PICTURES_DIR",
        "XDG_VIDEOS_DIR",
        "XDG_MUSIC_DIR",
        "OneDrive",
        "OneDriveConsumer",
        "OneDriveCommercial",
    ]
    .iter()
    .fold(HostEnv::new(Os::Windows, home.clone()), |env, name| {
        env.with_var(name, moved.join(name).to_string_lossy())
    });
    let mut shared: Vec<PathBuf> = [
        "Pictures",
        "Videos",
        "Music",
        "Movies",
        "OneDrive",
        "OneDrive/Documents",
        "OneDrive/Desktop",
        "OneDrive/Downloads",
        "OneDrive/Pictures",
        "OneDrive/Videos",
        "OneDrive/Music",
    ]
    .iter()
    .map(|p| home.join(p))
    .collect();
    shared.extend(["PICTURES", "XDG_MUSIC_DIR", "OneDriveCommercial"].map(|v| moved.join(v)));
    shared.push(moved.join("OneDriveCommercial").join("Documents"));

    for folder in &shared {
        let game = folder.join("Game");
        assert!(is_shared_folder(&env, None, folder).unwrap(), "{folder:?}");
        assert!(!is_shared_folder(&env, None, &game).unwrap(), "{game:?}");
    }
    let context = ResolveContext {
        env,
        runtime: Runtime::Native,
        install_dir: dir.path().join("install"),
        prefix: None,
        users: StoreUsers::default(),
    };
    let rules = [
        SavePathRule::file("%USERPROFILE%/Pictures", vec![]),
        SavePathRule::file("%USERPROFILE%/OneDrive/Documents", vec![]),
        SavePathRule::file("%USERPROFILE%/Pictures/Game", vec![]),
    ];
    let found = resolve_rules(&context, &rules).unwrap();
    let broad: Vec<bool> = found.locations.iter().map(|l| l.broad).collect();
    assert_eq!(broad, [true, true, false], "{found:?}");
}

#[test]
fn a_link_to_a_media_folder_is_shared() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    fs::create_dir_all(home.join("Pictures/Game")).unwrap();
    let alias = dir.path().join("alias");
    link(&home.join("Pictures"), &alias);
    let env = HostEnv::new(Os::Windows, home);

    assert!(is_shared_folder(&env, None, &alias).unwrap());
    assert!(!is_shared_folder(&env, None, &alias.join("Game")).unwrap());
}
