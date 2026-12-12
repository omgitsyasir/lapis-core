use std::fs;

use super::*;
use crate::test_support::{contents, put, request};
use crate::{FsError, apply_overlay, hash_tree};

#[test]
fn reports_what_changed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for name in ["gone", "edited", "saves/one", "saves/two", "same"] {
        put(root, name, b"original");
    }
    let expected = hash_tree(root).unwrap();
    let clean = verify_tree_hash(root, &expected, &[]).unwrap();
    assert!(clean.is_ok() && clean.added.is_empty());
    assert_eq!(clean.actual, expected.root);

    put(root, "extra", b"new");
    put(root, "saves/one", b"changed");
    fs::remove_file(root.join("saves/two")).unwrap();
    let mutable = ["Saves\\".to_owned()];
    let report = verify_tree_hash(root, &expected, &mutable).unwrap();
    assert!(report.is_ok());
    assert_eq!(report.added, ["extra"]);
    assert_eq!(report.mutable_changed, ["saves/one", "saves/two"]);

    fs::remove_file(root.join("gone")).unwrap();
    put(root, "edited", b"changed");
    let before = contents(root);
    let report = verify_tree_hash(root, &expected, &mutable).unwrap();
    assert!(!report.is_ok());
    assert_eq!(report.missing, ["gone"]);
    assert_eq!(report.modified, ["edited"]);
    assert_eq!(contents(root), before);
}

#[test]
fn a_damaged_backup_is_a_modification_and_drift_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "game.exe", b"original");
    let expected = hash_tree(root).unwrap();
    let overlay = request("gbe", &[("game.exe", b"patched"), ("emu.dll", b"emu")]);
    apply_overlay(root, &overlay).unwrap();

    put(root, "emu.dll", b"tweaked");
    let report = verify_tree_hash(root, &expected, &[]).unwrap();
    assert!(report.is_ok() && report.added.is_empty());
    assert_eq!(report.overlay_drift, ["emu.dll"]);

    put(root, ".lapis-vanilla/files/game.exe", b"tampered");
    let report = verify_tree_hash(root, &expected, &[]).unwrap();
    assert_eq!(report.modified, ["game.exe"]);
}

#[test]
fn a_missing_root_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let expected = hash_tree(dir.path()).unwrap();
    assert!(matches!(
        verify_tree_hash(&dir.path().join("nope"), &expected, &[]),
        Err(FsError::MissingRoot(_))
    ));
}
