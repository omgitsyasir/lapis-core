use std::fs;
use std::path::Path;

use super::*;

fn tree() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("bin/nested")).unwrap();
    for file in ["game.exe", "bin/game.exe"] {
        fs::write(dir.path().join(file), "MZ").unwrap();
    }
    dir
}

fn action(executable: &str, working_dir: Option<&str>) -> LaunchAction {
    let mut action = LaunchAction::primary("Play", executable);
    action.working_dir = working_dir.map(str::to_owned);
    action
}

fn check(dir: &Path, executable: &str, working_dir: Option<&str>) -> Result<(), String> {
    check_actions(dir, &[action(executable, working_dir)])
}

#[test]
fn safe_actions_in_the_tree_pass() {
    let dir = tree();
    assert!(check(dir.path(), "game.exe", None).is_ok());
    for working in [".", "", "./", "bin", "bin/", "./bin"] {
        let result = check(dir.path(), "./bin/game.exe", Some(working));
        assert!(result.is_ok(), "{working:?}: {result:?}");
    }
    assert!(check_actions(dir.path(), &[]).is_ok());
}

#[test]
fn a_path_that_leaves_the_install_or_is_not_one_is_refused() {
    let dir = tree();
    for executable in [
        "../game.exe",
        "/abs/game.exe",
        "C:/game.exe",
        "\\\\server\\share\\game.exe",
        "bin//game.exe",
        "missing.exe",
        "bin",
        "bin/nested",
        "",
    ] {
        assert!(check(dir.path(), executable, None).is_err(), "{executable}");
    }
    for working in ["..", "/tmp", "\\x", "bin/../..", "C:/x"] {
        assert!(
            check(dir.path(), "game.exe", Some(working)).is_err(),
            "{working}"
        );
    }
}

#[test]
fn environment_and_too_many_actions_are_refused() {
    let dir = tree();
    let mut with_env = action("game.exe", None);
    with_env.env.insert("A".to_owned(), "b".to_owned());
    assert!(check_actions(dir.path(), &[with_env]).is_err());
    let many = vec![action("game.exe", None); 65];
    assert!(check_actions(dir.path(), &many).is_err());
    assert!(check_actions(dir.path(), &many[..64]).is_ok());
}

#[test]
fn links_are_never_followed() {
    let dir = tree();
    let root = dir.path();
    #[cfg(unix)]
    let link = |from: &str, to: &Path| std::os::unix::fs::symlink(to, root.join(from)).is_ok();
    #[cfg(windows)]
    let link = |from: &str, to: &Path| {
        if to.is_dir() {
            std::os::windows::fs::symlink_dir(to, root.join(from)).is_ok()
        } else {
            std::os::windows::fs::symlink_file(to, root.join(from)).is_ok()
        }
    };
    if !link("alias.exe", &root.join("game.exe")) {
        return;
    }
    assert!(check(root, "alias.exe", None).is_err());
    assert!(link("folder", &root.join("bin")));
    assert!(check(root, "folder/game.exe", None).is_err());
}
