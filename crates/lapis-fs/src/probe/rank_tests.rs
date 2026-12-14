use std::fs;
use std::path::Path;

use crate::probe::test_pe::TestPe;
use crate::probe::{ProbeLimits, probe_folder};
use crate::test_support::put;

fn exe(root: &Path, rel: &str) {
    put(root, rel, &TestPe::gui().build());
}

fn paths(root: &Path, title: &str) -> Vec<String> {
    probe_folder(root, title, &ProbeLimits::default())
        .unwrap()
        .exe_candidates
        .into_iter()
        .map(|c| c.path)
        .collect()
}

#[test]
fn unity_tree_excludes_helpers_and_penalises_launchers() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for rel in [
        "Game.exe",
        "UnityCrashHandler64.exe",
        "unins000.exe",
        "_CommonRedist/vcredist_x64.exe",
        "Game Launcher.exe",
    ] {
        exe(root, rel);
    }
    fs::create_dir(root.join("Game_Data")).unwrap();

    let probe = probe_folder(root, "Game", &ProbeLimits::default()).unwrap();
    let list: Vec<&str> = probe
        .exe_candidates
        .iter()
        .map(|c| c.path.as_str())
        .collect();
    assert_eq!(list, ["Game.exe", "Game Launcher.exe"]);
    let first = &probe.exe_candidates[0];
    assert!(first.reasons.iter().any(|r| r.starts_with("unity-data")));
    assert!(
        probe.exe_candidates[1]
            .reasons
            .iter()
            .any(|r| r.starts_with("launcher-helper"))
    );
    assert_eq!(paths(root, "Game"), list);
}

#[test]
fn unreal_shipping_beats_the_root_stub() {
    let dir = tempfile::tempdir().unwrap();
    exe(dir.path(), "Game.exe");
    exe(dir.path(), "Game/Binaries/Win64/Game-Win64-Shipping.exe");
    let probe = probe_folder(dir.path(), "Game", &ProbeLimits::default()).unwrap();
    assert_eq!(
        probe.exe_candidates[0].path,
        "Game/Binaries/Win64/Game-Win64-Shipping.exe"
    );
    assert!(
        probe.exe_candidates[0]
            .reasons
            .iter()
            .any(|r| r.starts_with("unreal-shipping"))
    );
}

#[test]
fn a_lone_launcher_is_kept_without_the_penalty() {
    let dir = tempfile::tempdir().unwrap();
    exe(dir.path(), "Game Launcher.exe");
    let probe = probe_folder(dir.path(), "Game", &ProbeLimits::default()).unwrap();
    assert_eq!(probe.exe_candidates.len(), 1);
    assert!(
        !probe.exe_candidates[0]
            .reasons
            .iter()
            .any(|r| r.starts_with("launcher-helper"))
    );
}

#[test]
fn only_the_top_sixteen_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..20 {
        exe(dir.path(), &format!("tool{i:02}.exe"));
    }
    assert_eq!(paths(dir.path(), "Game").len(), 16);
}
