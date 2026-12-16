use std::collections::BTreeSet;
use std::fs;
use std::time::{Duration, SystemTime};

use tempfile::TempDir;

use super::*;

const DAY: Duration = Duration::from_secs(86_400);

fn aged(blobs: &BlobStore, content: &[u8], age: Duration) -> String {
    let (hex, _) = blobs.put_bytes(content).unwrap();
    let file = fs::OpenOptions::new()
        .write(true)
        .open(blobs.path(&hex).unwrap())
        .unwrap();
    file.set_modified(SystemTime::now() - age).unwrap();
    hex
}

fn setup() -> (TempDir, BlobStore) {
    let dir = TempDir::new().unwrap();
    let blobs = BlobStore::new(dir.path().join("blobs"));
    (dir, blobs)
}

#[test]
fn an_old_unrooted_blob_goes_and_the_rest_stays() {
    let (_dir, blobs) = setup();
    let gone = aged(&blobs, b"unreferenced", 3 * DAY);
    let rooted = aged(&blobs, b"referenced", 3 * DAY);
    let young = aged(&blobs, b"fresh", Duration::from_secs(60));
    let roots = BTreeSet::from([rooted.clone()]);

    let report = blobs
        .sweep(&roots, BLOB_GC_MIN_AGE, SystemTime::now())
        .unwrap();

    assert_eq!(
        report,
        SweepReport {
            kept: 2,
            deleted: 1,
            deleted_bytes: 12,
            failed: 0
        }
    );
    assert!(!blobs.contains(&gone));
    assert!(blobs.contains(&rooted));
    assert!(blobs.contains(&young));
}

#[test]
fn incoming_and_foreign_names_are_never_touched() {
    let (_dir, blobs) = setup();
    let incoming = blobs.incoming_path().unwrap();
    fs::write(&incoming, b"half written").unwrap();
    let foreign = blobs.root().join("ab").join("notes.txt");
    fs::create_dir_all(foreign.parent().unwrap()).unwrap();
    fs::write(&foreign, b"mine").unwrap();
    let stray = blobs.root().join("stray");
    fs::write(&stray, b"x").unwrap();
    for path in [&incoming, &foreign, &stray] {
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - 30 * DAY).unwrap();
    }

    let far = SystemTime::now() + 30 * DAY;
    let report = blobs.sweep(&BTreeSet::new(), BLOB_GC_MIN_AGE, far).unwrap();

    assert_eq!(report, SweepReport::default());
    assert!(incoming.exists() && foreign.exists() && stray.exists());
}

#[test]
fn an_empty_shard_folder_is_removed() {
    let (_dir, blobs) = setup();
    let gone = aged(&blobs, b"x", 3 * DAY);
    let shard = blobs.path(&gone).unwrap().parent().unwrap().to_path_buf();

    blobs
        .sweep(&BTreeSet::new(), BLOB_GC_MIN_AGE, SystemTime::now())
        .unwrap();

    assert!(!shard.exists());
    assert!(blobs.root().exists());
}

#[test]
fn a_store_that_does_not_exist_yet_is_empty() {
    let (_dir, blobs) = setup();
    let report = blobs
        .sweep(&BTreeSet::new(), BLOB_GC_MIN_AGE, SystemTime::now())
        .unwrap();
    assert_eq!(report, SweepReport::default());
}
