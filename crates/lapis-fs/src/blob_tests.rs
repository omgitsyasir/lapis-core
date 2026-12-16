use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::time::{Duration, SystemTime};

use tempfile::TempDir;

use super::*;
use crate::hash_bytes;

thread_local! {
    static HOOK: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Called by `keep` between deciding the blob is there and refreshing its age.
pub(super) fn between_decision_and_touch() {
    HOOK.with(|hook| {
        if let Some(run) = hook.borrow().as_ref() {
            run();
        }
    });
}

fn store() -> (TempDir, BlobStore) {
    let dir = TempDir::new().unwrap();
    let blobs = BlobStore::new(dir.path().join("blobs"));
    (dir, blobs)
}

fn incoming(blobs: &BlobStore) -> usize {
    match fs::read_dir(blobs.root().join(".incoming")) {
        Ok(entries) => entries.count(),
        Err(_) => 0,
    }
}

#[test]
fn a_blob_is_named_by_the_hash_of_its_content() {
    let (dir, blobs) = store();
    let source = dir.path().join("save.sav");
    fs::write(&source, b"slot one").unwrap();

    let (hex, size) = blobs.put_file(&source).unwrap();

    assert_eq!(hex, hash_bytes(b"slot one"));
    assert_eq!(size, 8);
    let path = blobs.root().join(&hex[..2]).join(&hex);
    assert_eq!(blobs.path(&hex).unwrap(), path);
    assert_eq!(fs::read(path).unwrap(), b"slot one");
    assert!(blobs.contains(&hex));
    assert!(blobs.verify(&hex).unwrap());
    assert_eq!(incoming(&blobs), 0);
    assert_eq!(blobs.put_bytes(b"slot one").unwrap(), (hex, 8));
}

#[test]
fn the_same_bytes_are_one_file_and_start_their_age_over() {
    let (_dir, blobs) = store();
    let (hex, _) = blobs.put_bytes(b"same").unwrap();
    let path = blobs.path(&hex).unwrap();
    let old = SystemTime::now() - Duration::from_secs(3 * 86_400);
    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_modified(old).unwrap();
    drop(file);

    blobs.put_bytes(b"same").unwrap();

    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    assert!(modified > old + Duration::from_secs(86_400));
    let shard = fs::read_dir(path.parent().unwrap()).unwrap().count();
    assert_eq!(shard, 1);
    assert_eq!(incoming(&blobs), 0);
}

#[test]
fn a_changed_file_is_found_on_verify_and_read() {
    let (_dir, blobs) = store();
    let (hex, _) = blobs.put_bytes(b"good").unwrap();
    assert_eq!(blobs.read_verified(&hex).unwrap(), b"good");

    fs::write(blobs.path(&hex).unwrap(), b"rot!").unwrap();

    assert!(!blobs.verify(&hex).unwrap());
    assert!(matches!(
        blobs.read_verified(&hex),
        Err(FsError::BlobCorrupt { expected, actual })
            if expected == hex && actual == hash_bytes(b"rot!")
    ));
    // Putting the content again replaces the damaged copy.
    blobs.put_bytes(b"good").unwrap();
    assert_eq!(blobs.read_verified(&hex).unwrap(), b"good");
}

#[test]
fn a_missing_blob_is_not_there() {
    let (_dir, blobs) = store();
    let hex = hash_bytes(b"nothing");
    assert!(!blobs.contains(&hex));
    assert!(!blobs.verify(&hex).unwrap());
    assert!(!blobs.keep(&hex).unwrap());
    assert!(blobs.read_verified(&hex).is_err());
}

#[test]
fn receive_takes_a_matching_file_in_and_refuses_a_wrong_one() {
    let (_dir, blobs) = store();
    let hex = hash_bytes(b"from afar");
    let wrong = blobs.incoming_path().unwrap();
    fs::write(&wrong, b"from afar!").unwrap();

    let refused = blobs.receive(&wrong, &hex);

    assert!(matches!(refused, Err(FsError::BlobCorrupt { .. })));
    assert!(!blobs.contains(&hex));
    assert!(!wrong.exists());

    let good = blobs.incoming_path().unwrap();
    fs::write(&good, b"from afar").unwrap();
    assert_eq!(blobs.receive(&good, &hex).unwrap(), 9);
    assert!(blobs.verify(&hex).unwrap());
    assert!(!good.exists());
}

#[test]
fn adopt_moves_a_good_file_and_leaves_a_corrupt_one() {
    let (dir, blobs) = store();
    let hex = hash_bytes(b"old save");
    let source = dir.path().join("old");
    fs::write(&source, b"old save").unwrap();

    assert!(blobs.adopt(&source, &hex).unwrap());
    assert!(!source.exists());
    assert!(blobs.verify(&hex).unwrap());

    // The target is already there: the source goes.
    fs::write(&source, b"old save").unwrap();
    assert!(blobs.adopt(&source, &hex).unwrap());
    assert!(!source.exists());

    fs::write(&source, b"other").unwrap();
    assert!(!blobs.adopt(&source, &hex).unwrap());
    assert!(source.exists());
}

#[test]
fn names_that_are_not_hashes_are_refused() {
    let (_dir, blobs) = store();
    for name in ["", "abc", "../x", &"A".repeat(64), &"g".repeat(64)] {
        assert!(matches!(blobs.path(name), Err(FsError::InvalidBlobName(_))));
    }
    assert!(!blobs.contains("abc"));
    assert!(blobs.verify("abc").is_err());
}

#[test]
fn a_failed_write_leaves_nothing_behind() {
    let (dir, blobs) = store();
    assert!(blobs.put_file(&dir.path().join("missing")).is_err());
    assert_eq!(incoming(&blobs), 0);
}

#[test]
fn keep_reports_a_blob_that_the_sweep_deletes_before_it_is_touched_as_missing() {
    let (dir, blobs) = store();
    let (hex, _) = blobs.put_bytes(b"reused save").unwrap();
    let path = blobs.path(&hex).unwrap();
    let old = SystemTime::now() - Duration::from_secs(3 * 86_400);
    let age = || {
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(old).unwrap();
    };
    age();
    // The sweep runs right after `keep` decided to reuse the blob.
    let sweeper = blobs.clone();
    HOOK.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            let gone = sweeper
                .sweep(
                    &BTreeSet::new(),
                    Duration::from_secs(86_400),
                    SystemTime::now(),
                )
                .unwrap();
            assert_eq!(gone.deleted, 1);
        }));
    });

    let kept = blobs.keep(&hex).unwrap();
    HOOK.with(|hook| *hook.borrow_mut() = None);

    assert!(!kept);
    assert!(!blobs.contains(&hex));
    // The caller then writes its own copy.
    let source = dir.path().join("save.sav");
    fs::write(&source, b"reused save").unwrap();
    assert_eq!(blobs.put_file(&source).unwrap().0, hex);
    assert!(blobs.verify(&hex).unwrap());
    assert!(blobs.keep(&hex).unwrap());
}
