#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer, SigningKey};
use lapis_domain::ExtensionManifest;
use lapis_extensions::{MANIFEST_NAME, canonical_bytes};
use support::*;

/// A good zip for `platform`, and its folder.
fn packed(platform: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = staging(dir.path());
    let output = pack(dir.path(), &root, &[], platform, "out");
    assert!(output.status.success(), "{}", stderr(&output));
    let zip = zip_path(&dir.path().join("out"), platform);
    (dir, zip)
}

/// Rewrites the zip with `change` applied to its entries, and verifies it.
fn altered(
    change: impl FnOnce(&mut Vec<(String, Vec<u8>)>),
    extra: &[&str],
) -> std::process::Output {
    let (dir, zip) = packed("linux");
    let mut all = entries(&zip);
    change(&mut all);
    let bad = dir.path().join("bad.zip");
    write_entries(&bad, &all);
    verify(&bad, extra)
}

fn assert_fails(output: &std::process::Output, message: &str) {
    assert_eq!(output.status.code(), Some(1), "{}", stdout(output));
    let error = stderr(output);
    assert!(error.starts_with("error: "), "{error}");
    assert!(error.contains(message), "'{message}' not in: {error}");
}

fn manifest_of(all: &[(String, Vec<u8>)]) -> ExtensionManifest {
    serde_json::from_slice(&all[0].1).unwrap()
}

#[test]
fn a_changed_byte_is_refused() {
    let output = altered(
        |all| {
            let data = all.iter_mut().find(|(n, _)| n == DATA).unwrap();
            data.1[0] ^= 1;
        },
        &[],
    );
    assert_fails(&output, "has been changed");
}

#[test]
fn an_unlisted_entry_is_refused() {
    let output = altered(|all| all.push(("extra.txt".into(), b"x".to_vec())), &[]);
    assert_fails(&output, "not listed in the manifest");
}

#[test]
fn zip_slip_is_refused() {
    let output = altered(|all| all.push(("../evil".into(), b"x".to_vec())), &[]);
    assert_fails(&output, "not listed in the manifest");

    let output = altered(
        |all| {
            let mut manifest = manifest_of(all);
            manifest.files[1].path = "../evil".into();
            all[0].1 = serde_json::to_vec(&manifest).unwrap();
        },
        &[],
    );
    assert_fails(&output, "unsafe path");
}

#[test]
fn a_missing_entry_point_fails_the_pack() {
    let dir = tempfile::tempdir().unwrap();
    let root = staging(dir.path());
    let manifest = template(dir.path(), &[], "bin/missing");
    let out = dir.path().join("out");
    let output = pack_with(&manifest, &root, "linux", &out, &seed_b64(&SEED), &[]);
    assert_fails(&output, "entry point 'bin/missing'");
    assert!(!zip_path(&out, "linux").exists());
}

#[test]
fn the_wrong_platform_is_refused() {
    let (_dir, zip) = packed("windows");
    let output = verify(&zip, &["--platform", "linux"]);
    assert_fails(&output, "not made for linux");
}

#[test]
fn a_template_for_other_platforms_fails_the_pack() {
    let dir = tempfile::tempdir().unwrap();
    let root = staging(dir.path());
    let output = pack(dir.path(), &root, &["windows"], "linux", "out");
    assert_fails(&output, "does not list the platform linux");
}

#[test]
fn another_publisher_key_is_refused() {
    let (_dir, zip) = packed("linux");
    let other = public_key(&OTHER_SEED);
    let output = verify(&zip, &["--publisher-key", &other]);
    assert_fails(&output, "another publisher key");
}

#[test]
fn a_forged_signature_is_refused() {
    let output = altered(
        |all| {
            let mut manifest = manifest_of(all);
            let forger = SigningKey::from_bytes(&OTHER_SEED);
            let signature = forger.sign(&canonical_bytes(&manifest));
            manifest.signature = Some(STANDARD.encode(signature.to_bytes()));
            all[0].1 = serde_json::to_vec(&manifest).unwrap();
        },
        &[],
    );
    assert_fails(&output, "signature does not match");
}

#[test]
fn an_unsigned_package_is_refused() {
    let output = altered(
        |all| {
            let mut manifest = manifest_of(all);
            manifest.signature = None;
            manifest.publisher_key = None;
            manifest.entry_points.clear();
            manifest.kind = lapis_domain::ExtensionKind::Preset;
            manifest.provides = vec!["preset:test".into()];
            all[0].1 = serde_json::to_vec(&manifest).unwrap();
        },
        &[],
    );
    assert_fails(&output, "not signed");
}

#[cfg(unix)]
#[test]
fn a_link_in_the_staging_tree_fails_the_pack() {
    let dir = tempfile::tempdir().unwrap();
    let root = staging(dir.path());
    std::os::unix::fs::symlink(dir.path().join("template.json"), root.join("link")).unwrap();
    let output = pack(dir.path(), &root, &[], "linux", "out");
    assert_fails(&output, "'link' is a link");
}

#[test]
fn a_manifest_in_the_staging_tree_fails_the_pack() {
    for name in [MANIFEST_NAME, "Lapis-Extension.JSON"] {
        let dir = tempfile::tempdir().unwrap();
        let root = staging(dir.path());
        fs::write(root.join(name), "{}").unwrap();
        let output = pack(dir.path(), &root, &[], "linux", "out");
        assert_fails(&output, "root-level lapis-extension.json");
    }
}

#[test]
fn an_empty_staging_tree_fails_the_pack() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("empty");
    fs::create_dir(&root).unwrap();
    let output = pack(dir.path(), &root, &[], "linux", "out");
    assert_fails(&output, "holds no files");
}

#[test]
fn keygen_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let existing: &Path = &dir.path().join("publisher.key");
    fs::write(existing, "precious").unwrap();
    let output = run(&["keygen", "--out", &path(existing)], None);
    assert_fails(&output, "already exists");
    assert_eq!(fs::read_to_string(existing).unwrap(), "precious");
}

#[test]
fn an_output_folder_inside_the_root_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = staging(dir.path());
    let manifest = template(dir.path(), &[], ENTRY);
    for out in [root.join("dist"), root.join("a").join("b"), root.clone()] {
        let output = pack_with(&manifest, &root, "linux", &out, &seed_b64(&SEED), &[]);
        assert_fails(&output, "--out must not be inside --root");
    }
    assert!(!root.join("dist").exists());
}

#[cfg(unix)]
#[test]
fn a_backslash_or_colon_in_a_file_name_fails_the_pack() {
    for name in ["back\\slash", "co:lon"] {
        let dir = tempfile::tempdir().unwrap();
        let root = staging(dir.path());
        fs::write(root.join(name), "x").unwrap();
        let output = pack(dir.path(), &root, &[], "linux", "out");
        assert_fails(&output, "holds a backslash or colon");
    }
}

#[cfg(unix)]
#[test]
fn a_name_that_is_not_utf8_fails_the_pack() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let root = staging(dir.path());
    let name = std::ffi::OsStr::from_bytes(b"bad\xff");
    if fs::write(root.join(name), "x").is_err() {
        return; // the file system refuses non-UTF-8 names
    }
    let output = pack(dir.path(), &root, &[], "linux", "out");
    assert_fails(&output, "is not UTF-8");
}

#[cfg(unix)]
#[test]
fn the_zip_is_world_readable() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, zip) = packed("linux");
    let mode = fs::metadata(zip).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o644);
}
