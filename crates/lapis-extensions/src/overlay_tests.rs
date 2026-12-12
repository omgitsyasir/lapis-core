use std::fs;
use std::path::PathBuf;

use lapis_domain::ProtectionInfo;
use lapis_fs::FsError;

use super::*;
use crate::test_support::{Fixture, PACK_FILES, at, install, pack, publisher, write};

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

fn apply(fixture: &Fixture, game: &Path, protection: &ProtectionInfo) -> Result<OverlayManifest> {
    fixture
        .manager
        .apply_overlay("lapis.emu", game, protection, false, at(3))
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
