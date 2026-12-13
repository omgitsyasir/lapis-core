use std::fs::{self, File};

use super::*;
use crate::release::tests::package;
use crate::test_support::{PACK_FILES, pack, publisher};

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

#[test]
fn the_fingerprint_is_stable_and_shaped() {
    let key = publisher().key;
    let fingerprint = publisher_fingerprint(&key).unwrap();
    assert_eq!(publisher_fingerprint(&key).as_deref(), Some(&*fingerprint));

    let groups: Vec<&str> = fingerprint.split(':').collect();
    assert_eq!(groups.len(), 8);
    assert!(groups.iter().all(|g| {
        g.len() == 4
            && g.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }));

    let raw = STANDARD.decode(&key).unwrap();
    let hash = lapis_fs::hash_bytes(&raw);
    assert_eq!(fingerprint.replace(':', ""), hash[..32]);
}

#[test]
fn an_invalid_key_has_no_fingerprint() {
    for bad in ["", "not base64!", "AAAA", &STANDARD.encode([1u8; 31])] {
        assert_eq!(publisher_fingerprint(bad), None, "{bad}");
    }
}
