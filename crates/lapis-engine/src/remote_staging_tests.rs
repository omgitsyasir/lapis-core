use std::fs;

use super::*;

#[test]
fn clear_empties_both_folders_and_makes_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("r1");
    fs::create_dir_all(root.join("up")).unwrap();
    fs::write(root.join("up/x"), "x").unwrap();
    clear(&root).unwrap();
    assert!(root.join("up").is_dir() && root.join("down").is_dir());
    assert_eq!(fs::read_dir(root.join("up")).unwrap().count(), 0);
}

#[test]
fn an_upload_is_staged_under_its_hash_with_the_same_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("blob");
    fs::write(&source, "bytes").unwrap();
    let staged = stage_up(&dir.path().join("r1"), &source, "abc").unwrap();
    assert_eq!(staged.file_name().unwrap(), "abc");
    assert_eq!(fs::read(&staged).unwrap(), b"bytes");
    // Staging twice replaces.
    stage_up(&dir.path().join("r1"), &source, "abc").unwrap();
}

#[test]
fn a_regular_file_within_the_limit_is_moved_and_others_are_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("r1");
    let staged = down_path(&root).unwrap();
    fs::write(&staged, "12345").unwrap();
    let dest = dir.path().join("dest");
    assert_eq!(take_down(&staged, &dest, 5).unwrap(), 5);
    assert_eq!(fs::read(&dest).unwrap(), b"12345");
    assert!(!staged.exists());

    let big = down_path(&root).unwrap();
    fs::write(&big, "123456").unwrap();
    let error = take_down(&big, &dir.path().join("d2"), 5).unwrap_err();
    assert!(matches!(error, StagingError::TooLarge(6)));
    assert!(!big.exists());

    let folder = down_path(&root).unwrap();
    fs::create_dir(&folder).unwrap();
    let error = take_down(&folder, &dir.path().join("d3"), 5);
    assert!(matches!(error, Err(StagingError::NotRegular)));
}

#[test]
fn a_file_that_was_not_written_is_an_io_error() {
    let dir = tempfile::tempdir().unwrap();
    let error = take_down(&dir.path().join("none"), &dir.path().join("d"), 5);
    assert!(matches!(error, Err(StagingError::Io(_))));
}
