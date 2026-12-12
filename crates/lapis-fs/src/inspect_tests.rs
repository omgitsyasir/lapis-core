use std::fs;

use super::*;
use crate::test_support::{contents, pe, put, request};
use crate::{FsError, apply_overlay};

fn install() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "game.exe", &pe(".text"));
    dir
}

fn refused(root: &std::path::Path, protection: ProtectionInfo) {
    let mut overlay = request("gbe", &[("game.exe", b"emu")]);
    overlay.confirmed = true;
    overlay.protection = protection;
    let before = contents(root);

    assert!(matches!(
        apply_overlay(root, &overlay),
        Err(FsError::ProtectedTitle { .. })
    ));
    assert_eq!(contents(root), before);
}

#[test]
fn protected_titles_are_refused_even_when_confirmed() {
    let dir = install();
    let denuvo = ProtectionInfo {
        drm: vec!["Denuvo Anti-Tamper".into()],
        ..Default::default()
    };
    refused(dir.path(), denuvo);

    let dir = install();
    fs::create_dir(dir.path().join("EasyAntiCheat")).unwrap();
    refused(dir.path(), ProtectionInfo::default());

    let dir = install();
    put(dir.path(), "bin/BEService_x64.exe", b"x");
    refused(dir.path(), ProtectionInfo::default());

    let dir = install();
    put(dir.path(), "bin/core.dll", &pe(".vmp0"));
    refused(dir.path(), ProtectionInfo::default());
}

#[test]
fn a_marker_among_the_kept_originals_still_counts() {
    let dir = install();
    put(dir.path(), ".lapis-vanilla/files/x.dll", &pe(".vmp1"));
    assert_eq!(inspect_protection(dir.path()).unwrap().drm, ["VMProtect"]);
}

#[test]
fn names_only_match_whole() {
    let dir = install();
    for name in ["AdobeClient.dll", "youtubeservice.dll", "denuvo_notes.txt"] {
        put(dir.path(), name, b"MZ");
    }
    assert_eq!(
        inspect_protection(dir.path()).unwrap(),
        ProtectionInfo::default()
    );
}

#[test]
fn a_steam_stub_needs_confirmation() {
    let dir = install();
    put(dir.path(), "game.exe", &pe(".bind"));
    let mut overlay = request("gbe", &[("steam_api.dll", b"emu")]);
    assert!(matches!(
        apply_overlay(dir.path(), &overlay),
        Err(FsError::NeedsConfirmation)
    ));
    overlay.confirmed = true;
    apply_overlay(dir.path(), &overlay).unwrap();
}
