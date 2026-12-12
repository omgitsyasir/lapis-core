use std::fs::{self, File};
use std::time::{Duration, SystemTime};

use super::*;
use crate::test_support::{put, request};
use crate::{FsError, apply_overlay};

const GOLDEN: &str = "a4fd4c39fd101b3daa5c1f89cb49f8117f3ebac3d0d6894ef7361157c17e035b";
const EMPTY: &str = "439d45001ff7151d92d79b5f8bf18062d75285b1b6461f47a8239bc98dab3af6";

const BASE: &[(&str, &[u8])] = &[
    ("B.txt", b"upper\n"),
    ("a-b", b"dash\n"),
    ("a.txt", b"hello\n"),
    ("a/z", b"nested\n"),
    ("bin/game.exe", b"MZ"),
    ("data/\u{fc}n\u{ef}code.txt", b"x"),
    ("empty", b""),
];

fn install(files: &[(&str, &[u8])]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, bytes) in files {
        put(dir.path(), path, bytes);
    }
    dir
}

fn root_of(dir: &tempfile::TempDir) -> String {
    hash_tree(dir.path()).unwrap().root.hex().to_owned()
}

#[test]
fn golden_vectors() {
    assert_eq!(root_of(&install(BASE)), GOLDEN);
    assert_eq!(root_of(&install(&[])), EMPTY);
}

#[test]
fn excluded_entries_and_an_overlay_give_the_golden_root() {
    let dir = install(BASE);
    put(dir.path(), ".lancommander/manifest.yml", b"x");
    put(dir.path(), "LAPIS_TREE.json", b"{}");
    put(dir.path(), ".lapis-vanilla/notes", b"x");
    let overlay = request(
        "gbe",
        &[("bin/game.exe", b"other"), ("steam_api.dll", b"emu")],
    );
    apply_overlay(dir.path(), &overlay).unwrap();

    assert_eq!(root_of(&dir), GOLDEN);

    // Even with the replaced file gone, the original is what counts.
    fs::remove_file(dir.path().join("bin/game.exe")).unwrap();
    assert_eq!(root_of(&dir), GOLDEN);
}

#[test]
fn two_overlays_give_the_same_root() {
    let first = install(BASE);
    let second = install(BASE);
    apply_overlay(first.path(), &request("a", &[("a.txt", b"one")])).unwrap();
    apply_overlay(
        second.path(),
        &request("b", &[("B.txt", b"two"), ("n/e", b"w")]),
    )
    .unwrap();

    assert_eq!(root_of(&first), root_of(&second));
}

#[test]
fn order_and_mtime_do_not_matter_but_nested_names_do() {
    let reversed: Vec<_> = BASE.iter().rev().copied().collect();
    let dir = install(&reversed);
    File::options()
        .write(true)
        .open(dir.path().join("a.txt"))
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(5))
        .unwrap();
    fs::create_dir(dir.path().join("only-a-folder")).unwrap();
    assert_eq!(root_of(&dir), GOLDEN);

    put(dir.path(), "a/lapis_tree.json", b"{}");
    assert_ne!(root_of(&dir), GOLDEN);
}

#[test]
fn a_bad_manifest_or_pending_journal_is_an_error() {
    let dir = install(BASE);
    put(dir.path(), ".lapis-vanilla/overlay-x.json", b"not json");
    assert!(matches!(
        hash_tree(dir.path()),
        Err(FsError::InvalidManifest { .. })
    ));

    fs::remove_file(dir.path().join(".lapis-vanilla/overlay-x.json")).unwrap();
    put(dir.path(), ".lapis-vanilla/journal.json", b"{}");
    assert!(matches!(
        hash_tree(dir.path()),
        Err(FsError::RecoveryRequired(_))
    ));
}

#[test]
fn a_saved_manifest_round_trips_and_tampering_is_rejected() {
    let dir = install(BASE);
    assert_eq!(load_tree_manifest(dir.path()).unwrap(), None);
    let manifest = hash_tree(dir.path()).unwrap();
    save_tree_manifest(dir.path(), &manifest).unwrap();
    assert_eq!(
        load_tree_manifest(dir.path()).unwrap(),
        Some(manifest.clone())
    );

    let mut tampered = manifest;
    tampered.files.pop();
    save_tree_manifest(dir.path(), &tampered).unwrap();
    assert!(load_tree_manifest(dir.path()).is_err());
}

#[cfg(unix)]
#[test]
fn links_are_rejected() {
    let dir = install(BASE);
    std::os::unix::fs::symlink("a.txt", dir.path().join("link")).unwrap();
    assert!(matches!(hash_tree(dir.path()), Err(FsError::Symlink(_))));
}

#[cfg(unix)]
#[test]
fn names_differing_in_case_are_rejected() {
    let dir = install(&[("Data/a", b"1"), ("data/b", b"2")]);
    assert!(matches!(
        hash_tree(dir.path()),
        Err(FsError::CaseCollision { .. })
    ));
}
