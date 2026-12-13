#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::fs;

use support::*;
use zip::ZipArchive;

#[test]
fn keygen_pack_verify_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let keyfile = dir.path().join("publisher.key");
    let made = run(&["keygen", "--out", &path(&keyfile)], None);
    assert!(made.status.success(), "{}", stderr(&made));
    let public = field(&made, "publisherKey");
    let fingerprint = field(&made, "fingerprint");
    let seed = fs::read_to_string(&keyfile).unwrap();

    let root = staging(dir.path());
    let manifest = template(dir.path(), &[], ENTRY);
    let out = dir.path().join("out");
    let packed = pack_with(&manifest, &root, "linux", &out, seed.trim(), &[]);
    assert!(packed.status.success(), "{}", stderr(&packed));
    assert_eq!(field(&packed, "publisherKey"), public);
    assert_eq!(field(&packed, "fingerprint"), fingerprint);
    assert_eq!(field(&packed, "sha256").len(), 64);
    assert_eq!(field(&packed, "blake3").len(), 64);

    let zip = zip_path(&out, "linux");
    assert_eq!(field(&packed, "zip"), path(&zip));
    let checked = verify(&zip, &["--publisher-key", &public, "--platform", "linux"]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    assert_eq!(field(&checked, "ok"), "test.ext 0.0.1 linux");
    assert_eq!(field(&checked, "fingerprint"), fingerprint);

    // One platform listed, so none is needed.
    assert!(verify(&zip, &[]).status.success());
}

#[test]
fn packing_twice_gives_identical_zips() {
    let dir = tempfile::tempdir().unwrap();
    let root = staging(dir.path());
    for out in ["a", "b"] {
        let packed = pack(dir.path(), &root, &[], "windows", out);
        assert!(packed.status.success(), "{}", stderr(&packed));
    }
    let a = fs::read(zip_path(&dir.path().join("a"), "windows")).unwrap();
    let b = fs::read(zip_path(&dir.path().join("b"), "windows")).unwrap();
    assert_eq!(a, b);
}

#[test]
fn the_zip_is_laid_out_for_reproducibility() {
    let dir = tempfile::tempdir().unwrap();
    let root = staging(dir.path());
    pack(dir.path(), &root, &[], "linux", "out");

    let zip = zip_path(&dir.path().join("out"), "linux");
    let mut archive = ZipArchive::new(fs::File::open(&zip).unwrap()).unwrap();
    let mut names = Vec::new();
    for i in 0..archive.len() {
        let entry = archive.by_index(i).unwrap();
        assert!(!entry.is_dir(), "{}", entry.name());
        let time = entry.last_modified().unwrap();
        assert_eq!((time.year(), time.month(), time.day()), (1980, 1, 1));
        assert_eq!(time.hour() + time.minute() as u8 + time.second(), 0);
        names.push(entry.name().to_owned());
    }
    assert_eq!(names, ["lapis-extension.json", ENTRY, DATA]);
}

#[test]
fn the_version_override_lands_in_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let root = staging(dir.path());
    let manifest = template(dir.path(), &[], ENTRY);
    let out = dir.path().join("out");
    let seed = seed_b64(&SEED);
    let packed = pack_with(
        &manifest,
        &root,
        "macos",
        &out,
        &seed,
        &["--version", "2.3.4-rc.1"],
    );
    assert!(packed.status.success(), "{}", stderr(&packed));

    let zip = zip_path(&out, "macos");
    let json: serde_json::Value = serde_json::from_slice(&entries(&zip)[0].1).unwrap();
    assert_eq!(json["version"], "2.3.4-rc.1");
    assert_eq!(json["platforms"], serde_json::json!(["macos"]));
    assert_eq!(json["publisherKey"], public_key(&SEED));
    let checked = verify(&zip, &[]);
    assert_eq!(field(&checked, "ok"), "test.ext 2.3.4-rc.1 macos");

    let bad = pack_with(
        &manifest,
        &root,
        "macos",
        &out,
        &seed,
        &["--version", "one"],
    );
    assert_eq!(bad.status.code(), Some(1));
}
