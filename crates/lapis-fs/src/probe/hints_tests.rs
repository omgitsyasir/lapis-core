use crate::probe::hints::{is_config_candidate, near_config_files};
use crate::probe::test_pe::TestPe;
use crate::probe::{FormatMarker, MarkerKind, ProbeLimits, near_exe, probe_folder_hints};
use crate::test_support::put;

#[test]
fn markers_are_found_case_insensitively_with_their_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "steam_settings/achievements.json", b"[]");
    for rel in [
        "CODEX.ini",
        "steam_emu.ini",
        "OnlineFix.ini",
        "sub/ali213.INI",
        "x/rune.ini",
    ] {
        put(root, rel, b"x");
    }
    let (_, hints) = probe_folder_hints(root, "Game", &ProbeLimits::default()).unwrap();
    let mut found: Vec<(MarkerKind, String)> = hints
        .markers
        .iter()
        .map(|m| (m.kind, m.dir.clone()))
        .collect();
    found.sort_by_key(|(_, d)| d.clone());

    for expected in [
        (MarkerKind::SteamSettingsDir, ""),
        (MarkerKind::CodexIni, ""),
        (MarkerKind::SteamEmuIni, ""),
        (MarkerKind::OnlineFixIni, ""),
        (MarkerKind::Ali213Ini, "sub"),
        (MarkerKind::RuneIni, "x"),
    ] {
        assert!(
            found.contains(&(expected.0, expected.1.to_owned())),
            "{expected:?}"
        );
    }
    let ali = FormatMarker {
        kind: MarkerKind::Ali213Ini,
        dir: "sub".into(),
    };
    assert_eq!(ali.rel_path(), "sub/ALI213.ini");
}

#[test]
fn config_candidates_skip_markers_installers_and_emulator_folders() {
    for rel in [
        "game.ini",
        "a/b.cfg",
        "settings.json",
        "Config.json",
        "app.exe.config",
    ] {
        assert!(is_config_candidate(rel), "{rel}");
    }
    for rel in [
        "codex.ini",
        "desktop.ini",
        "unins000.ini",
        "steam_settings/configs.user.ini",
        "_CommonRedist/x.ini",
        "__Installer/setup.cfg",
        "Redist/vc.ini",
        "readme.txt",
        "other.json",
    ] {
        assert!(!is_config_candidate(rel), "{rel}");
    }
}

#[test]
fn near_means_the_exe_folder_or_two_levels_below() {
    assert!(near_exe("bin/game.ini", "bin/game.exe"));
    assert!(near_exe("bin/a/b/game.ini", "bin/game.exe"));
    assert!(!near_exe("bin/a/b/c/game.ini", "bin/game.exe"));
    assert!(!near_exe("other/game.ini", "bin/game.exe"));
    assert!(!near_exe("binary/game.ini", "bin/game.exe"));
    assert!(near_exe("cfg/game.ini", "game.exe"));
}

#[test]
fn config_files_near_the_top_exe_and_in_the_root_are_kept_and_capped() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "bin/Game.exe", &TestPe::gui().build());
    for rel in [
        "root.ini",
        "bin/game.cfg",
        "bin/cfg/settings.json",
        "far/away.ini",
    ] {
        put(root, rel, b"x");
    }
    put(root, "desktop.ini", b"x");
    put(root, "steam_settings/x.ini", b"x");
    let (probe, hints) = probe_folder_hints(root, "Game", &ProbeLimits::default()).unwrap();

    assert_eq!(probe.exe_candidates[0].path, "bin/Game.exe");
    assert_eq!(
        hints.config_files,
        ["root.ini", "bin/game.cfg", "bin/cfg/settings.json"]
    );

    let many: Vec<String> = (0..40).map(|i| format!("c{i:02}.ini")).collect();
    assert_eq!(near_config_files(&many, None).len(), 16);
}
