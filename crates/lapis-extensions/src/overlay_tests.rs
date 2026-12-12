use std::fs;
use std::path::PathBuf;

use lapis_domain::{AddRule, OverlayRules, ProtectionInfo};
use lapis_fs::FsError;

use super::*;
use crate::test_support::{Fixture, PACK_FILES, at, install, pack, publisher, sign, write};

const ORIGINALS: &[(&str, &[u8])] = &[
    ("steam_api64.dll", b"root original"),
    ("bin/x64/Steam_API64.DLL", b"nested original"),
    ("bin/other.dll", b"untouched"),
    (".lancommander/steam_api64.dll", b"launcher's own"),
];

/// An enabled pack and a game folder.
fn setup() -> (Fixture, PathBuf, PathBuf) {
    let fixture = Fixture::new();
    let folder = install(&fixture.root, &pack("Lapis.Emu", "1.0.0"), PACK_FILES);
    fixture.reload();
    fixture.enable("Lapis.Emu", "1.0.0");
    let game = fixture.dir.path().join("game");
    for (path, bytes) in ORIGINALS {
        write(&game.join(path), bytes);
    }
    (fixture, folder, game)
}

fn binding(extra: &[(&str, &str)]) -> OverlayBinding {
    OverlayBinding {
        extension_id: "lapis.emu".into(),
        confirmed: false,
        extra_files: extra
            .iter()
            .map(|(path, text)| OverlayTextFile {
                path: (*path).into(),
                text: (*text).into(),
            })
            .collect(),
    }
}

fn apply(fixture: &Fixture, game: &Path, protection: &ProtectionInfo) -> Result<OverlayManifest> {
    fixture
        .manager
        .apply_overlay(&binding(&[]), game, protection, at(3))
}

/// An enabled pack that only adds `rules`, as (path, source, beside).
fn adding(rules: &[(&str, &str, Option<&str>)]) -> Fixture {
    let files: &[(&str, &[u8])] = &[("files/a.txt", b"added"), ("files/b.txt", b"other")];
    let fixture = Fixture::new();
    let mut manifest = pack("Lapis.Emu", "1.0.0");
    manifest.files = crate::test_support::manifest("x", ExtensionKind::Overlay, files).files;
    manifest.overlay = Some(OverlayRules {
        replace: Vec::new(),
        add: rules
            .iter()
            .map(|(path, source, beside)| AddRule {
                path: (*path).into(),
                source: (*source).into(),
                beside: beside.map(Into::into),
            })
            .collect(),
    });
    sign(&mut manifest);
    install(&fixture.root, &manifest, files);
    fixture.reload();
    fixture.enable("Lapis.Emu", "1.0.0");
    fixture
}

fn assert_untouched(game: &Path) {
    for (path, bytes) in ORIGINALS {
        assert_eq!(fs::read(game.join(path)).unwrap(), *bytes, "{path}");
    }
    for (path, _) in ORIGINALS {
        let backup = game.join(".lapis-vanilla/files").join(path);
        assert!(!backup.exists(), "{path} still backed up");
    }
}

#[test]
fn replaces_matching_files_and_restores_them() {
    let (fixture, _, game) = setup();
    let written = apply(&fixture, &game, &ProtectionInfo::default()).unwrap();

    assert_eq!(written.provider, "lapis.emu");
    assert_eq!(written.version.as_deref(), Some("1.0.0"));
    assert_eq!(written.files.len(), 2);
    for (path, original) in &ORIGINALS[..2] {
        assert_eq!(fs::read(game.join(path)).unwrap(), PACK_FILES[0].1);
        let backup = game.join(".lapis-vanilla/files").join(path);
        assert_eq!(fs::read(backup).unwrap(), *original);
    }
    let (launchers, bytes) = ORIGINALS[3];
    assert_eq!(fs::read(game.join(launchers)).unwrap(), bytes);
    // Again, over itself.
    apply(&fixture, &game, &ProtectionInfo::default()).unwrap();

    // Removing works although the pack is now disabled and untrusted.
    fixture.manager.set_enabled("lapis.emu", false).unwrap();
    fixture.manager.untrust_publisher(&publisher().key).unwrap();
    fixture.manager.remove_overlay("Lapis.Emu", &game).unwrap();
    assert_untouched(&game);
}

#[test]
fn a_disabled_pack_is_not_applied() {
    let (fixture, _, game) = setup();
    fixture.manager.set_enabled("lapis.emu", false).unwrap();
    let result = apply(&fixture, &game, &ProtectionInfo::default());
    assert!(matches!(result, Err(ExtensionError::Disabled(_))));
    assert_untouched(&game);
}

#[test]
fn an_untrusted_or_tampered_pack_is_not_applied() {
    let (fixture, folder, game) = setup();
    write(&folder.join(PACK_FILES[0].0), b"tampered");
    let result = apply(&fixture, &game, &ProtectionInfo::default());
    assert!(matches!(result, Err(ExtensionError::NotUsable { .. })));
    assert!(fixture.reasons("Lapis.Emu").contains("has been changed"));
    assert_untouched(&game);

    write(&folder.join(PACK_FILES[0].0), PACK_FILES[0].1);
    fixture.manager.untrust_publisher(&publisher().key).unwrap();
    let result = apply(&fixture, &game, &ProtectionInfo::default());
    assert!(matches!(result, Err(ExtensionError::NotUsable { .. })));
    assert_untouched(&game);
}

#[test]
fn nothing_to_replace_and_protected_titles_leave_the_folder_alone() {
    let (fixture, _, game) = setup();
    let empty = fixture.dir.path().join("empty");
    write(&empty.join("game.exe"), b"x");
    let result = apply(&fixture, &empty, &ProtectionInfo::default());
    assert!(matches!(result, Err(ExtensionError::NothingToReplace(_))));
    assert!(!empty.join(".lapis-vanilla").exists());

    let protected = ProtectionInfo {
        drm: vec!["Denuvo".into()],
        ..Default::default()
    };
    let result = apply(&fixture, &game, &protected);
    assert!(matches!(
        result,
        Err(ExtensionError::Fs(FsError::ProtectedTitle { .. }))
    ));
    assert_untouched(&game);
}

#[test]
fn a_beside_rule_adds_next_to_every_match() {
    let fixture = adding(&[
        ("cfg/a.txt", "files/a.txt", Some("steam_api.dll")),
        ("cfg/a.txt", "files/a.txt", Some("steam_api64.dll")),
        ("top.txt", "files/a.txt", None),
    ]);
    let game = fixture.dir.path().join("game");
    for path in [
        "steam_api.dll",
        "steam_api64.dll",
        "bin/x64/STEAM_API64.DLL",
    ] {
        write(&game.join(path), b"original");
    }

    let written = apply(&fixture, &game, &ProtectionInfo::default()).unwrap();

    let mut paths: Vec<_> = written.files.iter().map(|f| f.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["bin/x64/cfg/a.txt", "cfg/a.txt", "top.txt"]);
    for path in paths {
        assert_eq!(fs::read(game.join(path)).unwrap(), b"added", "{path}");
    }
    assert_eq!(fs::read(game.join("steam_api.dll")).unwrap(), b"original");

    fixture.manager.remove_overlay("lapis.emu", &game).unwrap();
    assert!(!game.join("cfg").exists() && !game.join("bin/x64/cfg").exists());
    assert!(!game.join("top.txt").exists());
}

#[test]
fn two_sources_on_one_path_are_refused() {
    let fixture = adding(&[
        ("a.txt", "files/a.txt", Some("x.dll")),
        ("a.txt", "files/b.txt", Some("y.dll")),
    ]);
    let game = fixture.dir.path().join("game");
    write(&game.join("x.dll"), b"x");
    write(&game.join("y.dll"), b"y");

    let result = apply(&fixture, &game, &ProtectionInfo::default());

    assert!(matches!(
        result,
        Err(ExtensionError::Fs(FsError::DuplicatePath(_)))
    ));
    assert!(!game.join("a.txt").exists());
}

#[test]
fn extra_files_go_with_the_pack_but_are_not_enough_alone() {
    let (fixture, _, game) = setup();
    let extra = binding(&[("steam_settings\\name.txt", "Player")]);
    let none = ProtectionInfo::default();

    let written = fixture
        .manager
        .apply_overlay(&extra, &game, &none, at(3))
        .unwrap();
    assert_eq!(written.files.len(), 3);
    let settings = game.join("steam_settings/name.txt");
    assert_eq!(fs::read_to_string(&settings).unwrap(), "Player");
    fixture.manager.remove_overlay("lapis.emu", &game).unwrap();
    assert!(!settings.exists());
    assert_untouched(&game);

    let empty = fixture.dir.path().join("empty");
    write(&empty.join("game.exe"), b"x");
    let result = fixture.manager.apply_overlay(&extra, &empty, &none, at(3));
    assert!(matches!(result, Err(ExtensionError::NothingToReplace(_))));
    assert!(!empty.join("steam_settings").exists());
}

#[test]
fn an_add_rule_on_a_replaced_file_with_its_source_applies_once() {
    let fixture = Fixture::new();
    let mut manifest = pack("Lapis.Emu", "1.0.0");
    if let Some(overlay) = manifest.overlay.as_mut() {
        overlay.add.push(AddRule {
            path: "steam_api64.dll".into(),
            source: PACK_FILES[0].0.into(),
            beside: Some("steam_api64.dll".into()),
        });
    }
    sign(&mut manifest);
    install(&fixture.root, &manifest, PACK_FILES);
    fixture.reload();
    fixture.enable("Lapis.Emu", "1.0.0");
    let game = fixture.dir.path().join("game");
    write(&game.join("steam_api64.dll"), b"original");

    let written = apply(&fixture, &game, &ProtectionInfo::default()).unwrap();

    assert_eq!(written.files.len(), 1);
    assert!(written.files[0].replaced);
}

/// Both are real files only where names are case-sensitive.
#[cfg(target_os = "linux")]
#[test]
fn matches_differing_only_in_case_are_refused_rather_than_dropped() {
    let (fixture, _, game) = setup();
    write(&game.join("Bin/x64/steam_api64.dll"), b"other case");

    let result = apply(&fixture, &game, &ProtectionInfo::default());

    assert!(matches!(
        result,
        Err(ExtensionError::Fs(FsError::DuplicatePath(_)))
    ));
    assert_untouched(&game);
}
