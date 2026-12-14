use std::fs;

use crate::FsError;
use crate::probe::test_pe::TestPe;
use crate::probe::{ProbeLimits, probe_folder};
use crate::test_support::put;

fn probe(root: &std::path::Path) -> lapis_domain::GameProbe {
    probe_folder(root, "Game", &ProbeLimits::default()).unwrap()
}

#[test]
fn anti_cheat_and_launcher_markers_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("EasyAntiCheat")).unwrap();
    fs::create_dir(root.join("Denuvo Anti-Cheat")).unwrap();
    for rel in [
        "BEClient_x64.dll",
        "vgk.sys",
        "PnkBstrA.exe",
        "AdobeClient.dll",
        "uplay_r1_loader64.dll",
        "EOSSDK-Win64-Shipping.dll",
        "PlayGTAV.exe",
        "Core/Activation64.dll",
        ".build.info",
    ] {
        put(root, rel, b"x");
    }
    let p = probe(root);
    for vendor in [
        "EasyAntiCheat",
        "BattlEye",
        "Vanguard",
        "PunkBuster",
        "Denuvo Anti-Cheat",
    ] {
        assert!(
            p.anti_cheat.contains(&vendor.to_owned()),
            "{vendor}: {:?}",
            p.anti_cheat
        );
    }
    assert_eq!(p.anti_cheat.len(), 5);
    for label in [
        "Ubisoft Connect",
        "Epic Online Services",
        "Rockstar Games Launcher",
        "EA app",
        "Battle.net",
    ] {
        assert!(p.launchers.contains(&label.to_owned()), "{label}");
    }
    let mut sorted = p.launchers.clone();
    sorted.sort();
    assert_eq!(p.launchers, sorted);
}

#[test]
fn adobe_client_matches_nothing() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "AdobeClient.dll", b"x");
    let p = probe(dir.path());
    assert!(p.anti_cheat.is_empty() && p.launchers.is_empty());
}

#[test]
fn a_missing_root_is_missing_root() {
    let dir = tempfile::tempdir().unwrap();
    let err = probe_folder(&dir.path().join("nope"), "G", &ProbeLimits::default());
    assert!(matches!(err, Err(FsError::MissingRoot(_))));
}

#[test]
fn deep_and_wide_trees_terminate() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "a/b/c/d/e/f/g/h/deep.exe",
        &TestPe::gui().build(),
    );
    put(dir.path(), "shallow.exe", &TestPe::gui().build());
    let limits = ProbeLimits {
        max_depth: 2,
        ..Default::default()
    };
    let p = probe_folder(dir.path(), "G", &limits).unwrap();
    assert_eq!(p.exe_candidates.len(), 1);

    for i in 0..30 {
        put(dir.path(), &format!("w/f{i}.txt"), b"x");
    }
    let limits = ProbeLimits {
        max_entries: 10,
        ..Default::default()
    };
    assert!(probe_folder(dir.path(), "G", &limits).is_ok());
}

#[test]
fn lapis_vanilla_is_not_visited() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        ".lapis-vanilla/Game.exe",
        &TestPe::gui().build(),
    );
    put(dir.path(), ".lapis-vanilla/EasyAntiCheat/x", b"x");
    let p = probe(dir.path());
    assert!(p.exe_candidates.is_empty() && p.anti_cheat.is_empty());
}

#[cfg(unix)]
#[test]
fn symlinks_are_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    put(outside.path(), "Game.exe", &TestPe::gui().build());
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
    assert!(probe(dir.path()).exe_candidates.is_empty());
}
