use std::fs::{self, File};

use super::*;
use crate::release::tests::package;
use crate::test_support::{PACK_FILES, pack};

fn archive(dir: &Path, bytes: &[u8]) -> File {
    let path = dir.join("asset.zip");
    fs::write(&path, bytes).unwrap();
    File::open(path).unwrap()
}

fn leftovers(scratch: &Path) -> usize {
    match fs::read_dir(scratch.join(".incoming")) {
        Ok(entries) => entries.count(),
        Err(_) => 0,
    }
}

#[test]
fn a_good_archive_passes_and_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let manifest = pack("emu", "1.0.0");
    let file = archive(dir.path(), &package(&manifest, PACK_FILES));

    let found = check_archive(file, scratch.path(), Os::Windows).unwrap();
    assert_eq!(found, manifest);
    assert_eq!(leftovers(scratch.path()), 0);
}

#[test]
fn a_bad_archive_fails_and_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let manifest = pack("emu", "1.0.0");
    let file = archive(
        dir.path(),
        &package(&manifest, &[(PACK_FILES[0].0, b"other")]),
    );

    assert!(check_archive(file, scratch.path(), Os::Windows).is_err());
    assert_eq!(leftovers(scratch.path()), 0);
}
