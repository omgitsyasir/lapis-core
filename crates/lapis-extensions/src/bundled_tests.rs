use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::ExtensionSource;

use crate::release::tests::{FakeSource, WINDOWS_ASSET, package};
use crate::test_support::{Fixture, LISTED_FILES, at, listed};
use crate::{BundledOutcome, ExtensionError, InstallRequest, RepoRef};

fn bundle(fixture: &Fixture, file: &str, id: &str, version: &str) -> PathBuf {
    let mut manifest = listed(id);
    manifest.version = version.into();
    let dir = fixture.dir.path().join("bundled");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(file), package(&manifest, LISTED_FILES)).unwrap();
    dir
}

fn open(fixture: &Fixture, dir: &Path) -> BundledOutcome {
    fixture.manager.install_bundled(dir, at(5))
}

fn installed(id: &str) -> BundledOutcome {
    BundledOutcome {
        installed: vec![id.into()],
        ..Default::default()
    }
}

#[test]
fn a_new_bundled_package_is_installed_enabled() {
    let fixture = Fixture::new();
    let dir = bundle(&fixture, "a.zip", "data", "1.0.0");
    assert_eq!(open(&fixture, &dir), installed("data"));
    let record = fixture.record("data");
    assert_eq!(record.source, ExtensionSource::Bundled);
    assert!(record.enabled);
    assert_eq!(record.problem, None);
}

#[test]
fn a_newer_version_updates_and_keeps_it_disabled() {
    let fixture = Fixture::new();
    let dir = bundle(&fixture, "a.zip", "data", "1.0.0");
    open(&fixture, &dir);
    fixture.manager.set_enabled("data", false).unwrap();

    bundle(&fixture, "a.zip", "data", "1.2.0");
    let outcome = open(&fixture, &dir);
    assert_eq!(outcome.updated, ["data"]);
    assert!(outcome.installed.is_empty() && outcome.failed.is_empty());
    let record = fixture.record("data");
    assert_eq!(record.version, "1.2.0");
    assert!(!record.enabled);
}

#[test]
fn the_same_or_an_older_version_changes_nothing() {
    let fixture = Fixture::new();
    let dir = bundle(&fixture, "a.zip", "data", "1.2.0");
    open(&fixture, &dir);
    assert_eq!(open(&fixture, &dir), BundledOutcome::default());
    bundle(&fixture, "a.zip", "data", "1.1.0");
    assert_eq!(open(&fixture, &dir), BundledOutcome::default());
    assert_eq!(fixture.record("data").version, "1.2.0");
}

#[test]
fn other_platforms_are_skipped_and_bad_zips_reported() {
    let fixture = Fixture::new();
    let mut linux = listed("tux");
    linux.platforms = vec!["linux".into()];
    let dir = bundle(&fixture, "c.zip", "data", "1.0.0");
    fs::write(dir.join("a.zip"), package(&linux, LISTED_FILES)).unwrap();
    fs::write(dir.join("b.zip"), b"not a zip").unwrap();
    fs::write(dir.join("notes.txt"), b"ignored").unwrap();

    let outcome = open(&fixture, &dir);
    assert_eq!(outcome.installed, ["data"]);
    assert_eq!(outcome.failed.len(), 1, "{outcome:?}");
    assert_eq!(outcome.failed[0].0, "b.zip");
    assert_eq!(fixture.manager.list().unwrap().len(), 1);
}

#[test]
fn a_missing_folder_installs_nothing() {
    let fixture = Fixture::new();
    let outcome = open(&fixture, &fixture.dir.path().join("none"));
    assert_eq!(outcome, BundledOutcome::default());
}

#[test]
fn a_user_install_of_the_same_id_is_never_replaced() {
    let fixture = Fixture::new();
    let zip = fixture.dir.path().join("mine.zip");
    fs::write(&zip, package(&listed("data"), LISTED_FILES)).unwrap();
    let fetched = fixture.manager.fetch_file(&zip).unwrap();
    fixture.manager.commit(fetched, at(1)).unwrap();

    let dir = bundle(&fixture, "a.zip", "data", "9.0.0");
    let outcome = open(&fixture, &dir);
    assert!(outcome.installed.is_empty() && outcome.updated.is_empty());
    assert_eq!(outcome.failed[0].0, "a.zip");
    let conflict = ExtensionError::SourceConflict("data".into()).to_string();
    assert_eq!(outcome.failed[0].1, conflict);
    let record = fixture.record("data");
    assert_eq!(
        (record.source, record.version.as_str()),
        (ExtensionSource::File, "1.0.0")
    );
}

#[test]
fn nothing_else_replaces_a_bundled_package() {
    let fixture = Fixture::new();
    let dir = bundle(&fixture, "a.zip", "data", "1.0.0");
    open(&fixture, &dir);

    let mut newer = listed("data");
    newer.version = "2.0.0".into();
    let zip = fixture.dir.path().join("mine.zip");
    fs::write(&zip, package(&newer, LISTED_FILES)).unwrap();
    let fetched = fixture.manager.fetch_file(&zip).unwrap();
    let error = fixture.manager.commit(fetched, at(9)).unwrap_err();
    assert!(
        matches!(error, ExtensionError::SourceConflict(_)),
        "{error}"
    );

    let folder =
        crate::test_support::install(&fixture.dir.path().join("src"), &newer, LISTED_FILES);
    let fetched = fixture.manager.fetch_folder(&folder).unwrap();
    let error = fixture.manager.commit(fetched, at(9)).unwrap_err();
    assert!(
        matches!(error, ExtensionError::SourceConflict(_)),
        "{error}"
    );
    assert_eq!(fixture.record("data").version, "1.0.0");

    let source = FakeSource::default();
    source.publish(
        "o/r",
        "2.0.0",
        1,
        &[(WINDOWS_ASSET, package(&newer, LISTED_FILES))],
    );
    let request = InstallRequest {
        repo: RepoRef::parse("o/r").unwrap(),
        tag: None,
        tag_prefix: None,
        asset_pattern: None,
        token: None,
    };
    let error = fixture
        .manager
        .fetch(&source, &request, &Default::default())
        .and_then(|fetched| fixture.manager.commit(fetched, at(9)))
        .unwrap_err();
    assert!(
        matches!(error, ExtensionError::SourceConflict(_)),
        "{error}"
    );
    assert_eq!(fixture.record("data").version, "1.0.0");
    assert_eq!(fixture.record("data").source, ExtensionSource::Bundled);
}
