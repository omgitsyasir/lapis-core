use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use lapis_domain::ApprovalState;

use super::*;
use crate::install::InstallRequest;
use crate::release::tests::{FakeSource, WINDOWS_ASSET, package, zip_with};
use crate::test_support::{Fixture, PACK_FILES, PRESET_FILES, at, pack, preset, publisher, sign};
use crate::{MANIFEST_NAME, RepoRef};

fn data(version: &str) -> Vec<u8> {
    let mut manifest = preset("data");
    manifest.version = version.into();
    package(&manifest, PRESET_FILES)
}

fn file(fixture: &Fixture, bytes: &[u8]) -> PathBuf {
    let path = fixture.dir.path().join("lapis-extension-windows.zip");
    fs::write(&path, bytes).unwrap();
    path
}

fn add(fixture: &Fixture, bytes: &[u8]) -> Result<lapis_domain::InstalledExtension> {
    let fetched = fixture.manager.fetch_file(&file(fixture, bytes))?;
    fixture.manager.commit(fetched, at(9))
}

fn add_release(fixture: &Fixture, asset: Vec<u8>) -> Result<lapis_domain::InstalledExtension> {
    let source = FakeSource::default();
    source.publish("o/r", "1.0.0", 1, &[(WINDOWS_ASSET, asset)]);
    let request = InstallRequest {
        repo: RepoRef::parse("o/r").unwrap(),
        tag: None,
        tag_prefix: None,
        asset_pattern: None,
        token: None,
    };
    let fetched = fixture
        .manager
        .fetch(&source, &request, &AtomicBool::new(false))?;
    fixture.manager.commit(fetched, at(9))
}

fn nothing_installed(fixture: &Fixture, id: &str) {
    assert!(!fixture.root.join(id).exists());
    assert!(fixture.manager.list().unwrap().is_empty());
    let incoming = fs::read_dir(fixture.root.join(".incoming"));
    assert_eq!(incoming.map(Iterator::count).unwrap_or(0), 0);
}

#[test]
fn a_data_package_installs_from_a_file_disabled() {
    let fixture = Fixture::new();
    let record = add(&fixture, &data("1.0.0")).unwrap();
    assert_eq!(record.source_key, "folder");
    assert!(!record.enabled);
    assert_eq!(record.approval, ApprovalState::NotRequired);
    assert!(
        fixture
            .root
            .join("data/1.0.0")
            .join(MANIFEST_NAME)
            .is_file()
    );
    let origin = fixture.manager.store.extension_origin("data").unwrap();
    assert!(origin.is_none());
}

#[test]
fn a_signed_executable_needs_approval() {
    let fixture = Fixture::new();
    fixture.manager.trust_publisher(&publisher()).unwrap();
    let record = add(&fixture, &package(&pack("pack", "1.0.0"), PACK_FILES)).unwrap();
    assert_eq!(record.source_key, "folder");
    assert!(!record.enabled);
    assert_eq!(record.approval, ApprovalState::Needed);
}

#[test]
fn installing_again_replaces_the_old_version_disabled() {
    let fixture = Fixture::new();
    fixture.manager.trust_publisher(&publisher()).unwrap();
    add(&fixture, &package(&pack("pack", "1.0.0"), PACK_FILES)).unwrap();
    fixture.enable("pack", "1.0.0");
    let record = add(&fixture, &package(&pack("pack", "2.0.0"), PACK_FILES)).unwrap();
    assert_eq!(record.version, "2.0.0");
    assert!(!record.enabled);
    assert_eq!(record.approval, ApprovalState::Needed);
    assert!(fixture.root.join(".replaced/pack/1.0.0").is_dir());
    assert!(!fixture.root.join("pack/1.0.0").exists());
}

#[test]
fn a_release_and_a_file_never_replace_each_other() {
    let fixture = Fixture::new();
    add_release(&fixture, data("1.0.0")).unwrap();
    let error = add(&fixture, &data("2.0.0")).unwrap_err();
    assert!(
        matches!(error, ExtensionError::SourceConflict(_)),
        "{error}"
    );
    assert_eq!(fixture.record("data").version, "1.0.0");
    assert_eq!(fixture.record("data").source_key, "github:o/r");

    let other = Fixture::new();
    add(&other, &data("1.0.0")).unwrap();
    let error = add_release(&other, data("2.0.0")).unwrap_err();
    assert!(
        matches!(error, ExtensionError::SourceConflict(_)),
        "{error}"
    );
    assert_eq!(other.record("data").source_key, "folder");
}

type Check = fn(&ExtensionError) -> bool;

#[test]
fn a_bad_file_installs_nothing() {
    let manifest = || pack("pack", "1.0.0");
    let good: Vec<(&str, &[u8])> = PACK_FILES.to_vec();
    let extra = |name: &str| {
        let mut files = good.clone();
        files.push((name, b"x".as_slice()));
        package(&manifest(), &files)
    };
    let mut escaping = manifest();
    escaping.files[0].path = "../x".into();
    sign(&mut escaping);
    let cases: Vec<(Vec<u8>, Check)> = vec![
        (
            package(&manifest(), &[(PACK_FILES[0].0, b"emulatoR")]),
            |e| matches!(e, ExtensionError::NotUsable { .. }),
        ),
        (extra("unlisted"), |e| {
            matches!(e, ExtensionError::BadArchive(_))
        }),
        (extra("../evil"), |e| {
            matches!(e, ExtensionError::BadArchive(_))
        }),
        (package(&escaping, &[("../x", b"emulator")]), |e| {
            matches!(e, ExtensionError::InvalidManifest(_))
        }),
        (package(&manifest(), &[(PACK_FILES[0].0, &[0; 64])]), |e| {
            matches!(e, ExtensionError::BadArchive(_))
        }),
        (zip_with(&good, |_| {}), |e| {
            matches!(e, ExtensionError::BadArchive(_))
        }),
    ];
    for (bytes, expected) in cases {
        let fixture = Fixture::new();
        let error = add(&fixture, &bytes).unwrap_err();
        assert!(expected(&error), "{error}");
        nothing_installed(&fixture, "pack");
    }
}

#[test]
fn a_copy_over_the_limit_fails() {
    let mut out = Vec::new();
    let error = copy_limited(&mut Cursor::new(vec![0u8; 5]), &mut out, 4).unwrap_err();
    assert!(matches!(error, ExtensionError::BadArchive(_)));
    out.clear();
    assert_eq!(
        copy_limited(&mut Cursor::new(vec![0u8; 4]), &mut out, 4).unwrap(),
        4
    );
}

#[test]
fn only_a_regular_file_is_taken() {
    let fixture = Fixture::new();
    let dir = fixture.dir.path().join("folder.zip");
    fs::create_dir(&dir).unwrap();
    let error = fixture.manager.fetch_file(&dir).unwrap_err();
    assert!(matches!(error, ExtensionError::BadArchive(_)), "{error}");

    let target = file(&fixture, &data("1.0.0"));
    let link = fixture.dir.path().join("link.zip");
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&target, &link).is_ok();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&target, &link).is_ok();
    if made {
        let error = fixture.manager.fetch_file(&link).unwrap_err();
        assert!(matches!(error, ExtensionError::BadArchive(_)), "{error}");
    }
    nothing_installed(&fixture, "data");
}
