use std::fs;

use super::*;
use crate::fault_point::{self, Point};
use crate::test_support::{contents, get, put, request};
use crate::{hash_tree, strip_all};

fn install() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "bin/game.exe", b"game v1");
    put(dir.path(), "bin/old.dll", b"old original");
    dir
}

/// Replaces two files and adds two, one in a new folder.
fn second_version() -> OverlayRequest {
    request(
        "gbe",
        &[
            ("bin/game.exe", b"patched v2"),
            ("new/deep/emu.ini", b"ini"),
            ("extra.dll", b"extra"),
        ],
    )
}

fn first_version() -> OverlayRequest {
    request(
        "gbe",
        &[("bin/old.dll", b"emu"), ("bin/game.exe", b"patched v1")],
    )
}

#[test]
fn applies_and_records_the_originals() {
    let dir = install();
    let manifest = apply_overlay(dir.path(), &first_version()).unwrap();

    assert_eq!(get(dir.path(), "bin/game.exe"), b"patched v1");
    assert_eq!(
        get(dir.path(), ".lapis-vanilla/files/bin/game.exe"),
        b"game v1"
    );
    assert!(manifest.files.iter().all(|f| f.replaced));
    assert!(!dir.path().join(".lapis-vanilla/journal.json").exists());
    assert!(!dir.path().join(".lapis-vanilla/staging").exists());
}

#[test]
fn reapply_keeps_the_first_original_and_restores_dropped_files() {
    let dir = install();
    let pristine = contents(dir.path());
    apply_overlay(dir.path(), &first_version()).unwrap();
    put(dir.path(), "bin/game.exe", b"user edit");
    apply_overlay(dir.path(), &second_version()).unwrap();

    assert_eq!(get(dir.path(), "bin/old.dll"), b"old original");
    assert_eq!(
        get(dir.path(), ".lapis-vanilla/files/bin/game.exe"),
        b"game v1"
    );
    assert_eq!(
        get(dir.path(), ".lapis-vanilla/drifted/bin/game.exe"),
        b"user edit"
    );
    assert!(!dir.path().join(".lapis-vanilla/files/bin/old.dll").exists());

    strip_all(dir.path()).unwrap();
    fs::remove_dir_all(dir.path().join(".lapis-vanilla")).unwrap();
    assert_eq!(contents(dir.path()), pristine);
}

#[test]
fn a_failure_after_any_swap_changes_nothing() {
    // Three installs plus one dropped file.
    for point in [1, 2, 3, 4]
        .map(Point::Swapped)
        .into_iter()
        .chain([Point::BackedUp])
    {
        let dir = install();
        apply_overlay(dir.path(), &first_version()).unwrap();
        let before = contents(dir.path());
        fault_point::plan(point, false);

        assert!(apply_overlay(dir.path(), &second_version()).is_err());
        assert_eq!(contents(dir.path()), before, "{point:?}");
    }
}

#[test]
fn a_failed_first_apply_leaves_no_folder() {
    for point in [Point::BackedUp, Point::Swapped(1)] {
        let dir = install();
        fault_point::plan(point, false);

        assert!(apply_overlay(dir.path(), &first_version()).is_err());
        assert!(!dir.path().join(".lapis-vanilla").exists(), "{point:?}");
    }
}

#[test]
fn a_crash_in_any_phase_is_recovered() {
    for point in [Point::BackedUp, Point::Swapped(2), Point::Swapped(4)] {
        let dir = install();
        apply_overlay(dir.path(), &first_version()).unwrap();
        let before = contents(dir.path());
        fault_point::plan(point, true);
        assert!(apply_overlay(dir.path(), &second_version()).is_err());
        assert!(hash_tree(dir.path()).is_err());

        assert!(recover_overlay(dir.path()).unwrap());
        assert_eq!(contents(dir.path()), before, "{point:?}");
    }

    let dir = install();
    apply_overlay(dir.path(), &first_version()).unwrap();
    fault_point::plan(Point::Committed, true);
    assert!(apply_overlay(dir.path(), &second_version()).is_err());
    assert!(recover_overlay(dir.path()).unwrap());
    assert_eq!(get(dir.path(), "bin/game.exe"), b"patched v2");
    assert!(!dir.path().join(".lapis-vanilla/files/bin/old.dll").exists());
    assert!(!recover_overlay(dir.path()).unwrap());
}

#[test]
fn paths_have_one_owner_and_stay_inside() {
    let dir = install();
    apply_overlay(dir.path(), &first_version()).unwrap();
    let before = contents(dir.path());

    let other = request("other", &[("BIN/Game.exe", b"mine")]);
    assert!(matches!(
        apply_overlay(dir.path(), &other),
        Err(FsError::PathOwned { .. })
    ));
    for bad in [
        "../x",
        "C:\\x",
        ".lapis-vanilla/x",
        "/x",
        "a//b",
        "con.txt",
        "a. ",
    ] {
        let overlay = request("other", &[(bad, b"x")]);
        assert!(
            matches!(
                apply_overlay(dir.path(), &overlay),
                Err(FsError::InvalidPath { .. })
            ),
            "{bad}"
        );
    }
    let twice = request("other", &[("y", b"1"), ("Y", b"2")]);
    assert!(apply_overlay(dir.path(), &twice).is_err());
    let nested = request("other", &[("y", b"1"), ("y/z", b"2")]);
    assert!(apply_overlay(dir.path(), &nested).is_err());
    let folder = request("other", &[("bin", b"1")]);
    assert!(matches!(
        apply_overlay(dir.path(), &folder),
        Err(FsError::TargetBlocked(_))
    ));
    assert!(apply_overlay(dir.path(), &request("Bad/Name", &[])).is_err());
    assert_eq!(contents(dir.path()), before);
}

#[test]
fn a_different_backup_is_never_overwritten() {
    let dir = install();
    put(
        dir.path(),
        ".lapis-vanilla/files/bin/game.exe",
        b"older original",
    );

    assert!(matches!(
        apply_overlay(dir.path(), &first_version()),
        Err(FsError::OrphanBackup(_))
    ));
    assert_eq!(
        get(dir.path(), ".lapis-vanilla/files/bin/game.exe"),
        b"older original"
    );
}

#[test]
fn a_failed_cleanup_after_the_commit_does_not_fail_the_apply() {
    let dir = install();
    apply_overlay(dir.path(), &first_version()).unwrap();
    fault_point::plan(Point::Cleanup, false);

    let manifest = apply_overlay(dir.path(), &second_version()).unwrap();
    assert_eq!(manifest.files.len(), 3);
    assert_eq!(get(dir.path(), "bin/game.exe"), b"patched v2");
    // The journal stays, so the cleanup is finished later.
    assert!(recover_overlay(dir.path()).unwrap());
    assert!(!dir.path().join(".lapis-vanilla/journal.json").exists());
}
