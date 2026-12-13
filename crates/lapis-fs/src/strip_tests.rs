use std::fs;

use super::*;
use crate::apply_overlay;
use crate::fault_point::{self, Point};
use crate::test_support::{contents, get, put, request};

fn overlaid() -> (
    tempfile::TempDir,
    std::collections::BTreeMap<String, Option<Vec<u8>>>,
) {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "game.exe", b"original");
    let pristine = contents(dir.path());
    let overlay = request("gbe", &[("game.exe", b"patched"), ("new/emu.dll", b"emu")]);
    apply_overlay(dir.path(), &overlay).unwrap();
    (dir, pristine)
}

fn without_vanilla(root: &Path) -> std::collections::BTreeMap<String, Option<Vec<u8>>> {
    let mut all = contents(root);
    all.retain(|path, _| !path.starts_with(".lapis-vanilla"));
    all
}

#[test]
fn a_newly_flagged_title_is_restored() {
    let (dir, pristine) = overlaid();
    let mut metadata = ProtectionInfo::default();
    assert!(!enforce_overlay_guard(dir.path(), &metadata).unwrap());

    metadata.anti_cheat.push("BattlEye".into());
    assert!(enforce_overlay_guard(dir.path(), &metadata).unwrap());
    assert_eq!(without_vanilla(dir.path()), pristine);
    assert!(!dir.path().join(".lapis-vanilla/files/game.exe").exists());
    assert!(!enforce_overlay_guard(dir.path(), &metadata).unwrap());
}

#[test]
fn drifted_files_are_kept_and_stripping_twice_is_safe() {
    let (dir, pristine) = overlaid();
    put(dir.path(), "new/emu.dll", b"user settings");

    strip_overlay(dir.path(), "gbe").unwrap();
    strip_overlay(dir.path(), "gbe").unwrap();
    assert_eq!(without_vanilla(dir.path()), pristine);
    assert_eq!(
        get(dir.path(), ".lapis-vanilla/drifted/new/emu.dll"),
        b"user settings"
    );
}

#[test]
fn stripping_leaves_no_empty_folders() {
    let (dir, pristine) = overlaid();

    strip_overlay(dir.path(), "gbe").unwrap();

    assert!(!dir.path().join(".lapis-vanilla").exists());
    assert_eq!(contents(dir.path()), pristine);
}

#[test]
fn a_missing_backup_leaves_the_file_in_place() {
    let (dir, _) = overlaid();
    fs::remove_file(dir.path().join(".lapis-vanilla/files/game.exe")).unwrap();

    let result = strip_all(dir.path());
    assert!(matches!(
        result,
        Err(FsError::StripIncomplete { paths }) if paths == ["game.exe"]
    ));
    assert_eq!(get(dir.path(), "game.exe"), b"patched");
    assert!(!dir.path().join("new").exists());
    assert_eq!(load_manifests(dir.path()).unwrap()[0].files.len(), 1);
    assert!(!recover_overlay(dir.path()).unwrap());
}

#[test]
fn an_interrupted_strip_rolls_forward() {
    let (dir, pristine) = overlaid();
    fault_point::plan(Point::Stripped(1), true);
    assert!(strip_all(dir.path()).is_err());

    assert!(recover_overlay(dir.path()).unwrap());
    assert_eq!(without_vanilla(dir.path()), pristine);
    assert!(load_manifests(dir.path()).unwrap().is_empty());
    assert!(!dir.path().join(".lapis-vanilla/files/game.exe").exists());
}

#[test]
fn the_overlay_hash_covers_only_its_own_files() {
    let (first, _) = overlaid();
    let (second, _) = overlaid();
    put(second.path(), "unrelated", b"x");
    let hash = |root: &Path| overlay_tree_hash(&load_manifests(root).unwrap()[0]);

    assert_eq!(hash(first.path()), hash(second.path()));
    assert!(hash(first.path()).starts_with("overlay:blake3:"));
}
