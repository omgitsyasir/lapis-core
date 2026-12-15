use std::fs;

use lapis_domain::ExtensionManifest;
use zip::write::SimpleFileOptions;

use super::*;
use crate::MANIFEST_NAME;
use crate::release::tests::{FakeSource, WINDOWS_ASSET, package, zip_with};
use crate::test_support::{
    Fixture, INI_FILES, LISTED_FILES, PACK_FILES, at, ini_pack, install, listed, pack, write,
};

fn request(repo: &str, tag: Option<&str>) -> InstallRequest {
    InstallRequest {
        repo: RepoRef::parse(repo).unwrap(),
        tag: tag.map(str::to_owned),
        tag_prefix: None,
        asset_pattern: None,
        token: None,
    }
}

fn add(
    fixture: &Fixture,
    source: &FakeSource,
    request: &InstallRequest,
) -> Result<InstalledExtension> {
    let fetched = fixture
        .manager
        .fetch(source, request, &AtomicBool::new(false))?;
    fixture.manager.commit(fetched, at(9))
}

type Check = fn(&ExtensionError) -> bool;

fn released(tag: &str, second: u32, asset: Vec<u8>) -> FakeSource {
    let source = FakeSource::default();
    source.publish("o/r", tag, second, &[(WINDOWS_ASSET, asset)]);
    source
}

fn data(version: &str) -> Vec<u8> {
    let mut manifest = listed("data");
    manifest.version = version.into();
    package(&manifest, LISTED_FILES)
}

/// Nothing of `id` was installed, and nothing is left of the attempt.
fn nothing_installed(fixture: &Fixture, id: &str) {
    assert!(!fixture.root.join(id).exists());
    assert!(fixture.manager.list().unwrap().is_empty());
    assert!(
        fixture
            .manager
            .store
            .extension_origins()
            .unwrap()
            .is_empty()
    );
    let incoming = fs::read_dir(fixture.root.join(".incoming"));
    assert_eq!(incoming.map(Iterator::count).unwrap_or(0), 0);
}

#[test]
fn an_install_is_recorded_but_never_enabled() {
    let fixture = Fixture::new();
    let source = released("v1.0.0", 1, package(&pack("pack", "1.0.0"), PACK_FILES));
    let record = add(&fixture, &source, &request("o/r", None)).unwrap();

    assert!(!record.enabled);
    assert_eq!(record.problem, None);
    assert_eq!(record.source_key, "github:o/r");
    assert_eq!(record.source, lapis_domain::ExtensionSource::Github);
    assert!(
        fixture
            .root
            .join("pack/1.0.0")
            .join(MANIFEST_NAME)
            .is_file()
    );
    let origin = fixture.manager.store.extension_origin("pack").unwrap();
    assert_eq!(origin.unwrap().tag, "v1.0.0");

    let data = released("v1.0.0", 1, data("1.0.0"));
    let record = add(&fixture, &data, &request("o/r", None));
    // The pack's repository is this one too, but the id is new.
    let record = record.unwrap();
    assert!(!record.enabled);
    assert_eq!(record.problem, None);
}

#[test]
fn an_update_of_an_enabled_executable_stays_enabled() {
    let fixture = Fixture::new();
    let source = released("1.0.0", 1, package(&pack("pack", "1.0.0"), PACK_FILES));
    add(&fixture, &source, &request("o/r", None)).unwrap();
    fixture.enable("pack");

    let next = package(&pack("pack", "2.0.0"), PACK_FILES);
    source.publish("o/r", "2.0.0", 2, &[(WINDOWS_ASSET, next)]);
    let record = add(&fixture, &source, &request("o/r", None)).unwrap();

    assert_eq!(record.version, "2.0.0");
    assert!(record.enabled);
    assert!(!fixture.root.join("pack/1.0.0").exists());
    assert!(fixture.root.join(".replaced/pack/1.0.0").is_dir());

    let older = add(&fixture, &source, &request("o/r", Some("1.0.0"))).unwrap();
    assert_eq!(older.version, "1.0.0");
    assert!(older.enabled);
    assert!(fixture.root.join(".replaced/pack/2.0.0").is_dir());
    assert!(!fixture.root.join(".replaced/pack/1.0.0").exists());
    assert!(!fixture.root.join("pack/2.0.0").exists());

    fixture.manager.set_enabled("pack", false).unwrap();
    let again = add(&fixture, &source, &request("o/r", Some("2.0.0"))).unwrap();
    assert!(!again.enabled);
}

#[test]
fn an_update_keeps_the_players_flag() {
    let fixture = Fixture::new();
    let source = released("1.0.0", 1, data("1.0.0"));
    add(&fixture, &source, &request("o/r", None)).unwrap();
    for (version, enabled) in [("2.0.0", true), ("3.0.0", false)] {
        fixture.manager.set_enabled("data", enabled).unwrap();
        source.publish("o/r", version, 2, &[(WINDOWS_ASSET, data(version))]);
        let record = add(&fixture, &source, &request("o/r", None)).unwrap();
        assert_eq!(
            (record.version.as_str(), record.enabled),
            (version, enabled)
        );
    }

    // A data package that now can run code is disabled until the player enables it.
    let source = FakeSource::default();
    let ini = package(&ini_pack("ini", "1.0.0"), INI_FILES);
    source.publish("o/ini", "1.0.0", 1, &[(WINDOWS_ASSET, ini)]);
    add(&fixture, &source, &request("o/ini", None)).unwrap();
    fixture.record_data_only("ini");
    let scripted = package(&pack("ini", "4.0.0"), PACK_FILES);
    source.publish("o/ini", "4.0.0", 3, &[(WINDOWS_ASSET, scripted)]);
    let record = add(&fixture, &source, &request("o/ini", None)).unwrap();
    assert!(record.is_executable && !record.enabled);
}

#[test]
fn a_bad_package_installs_nothing() {
    let manifest = || pack("pack", "1.0.0");
    let good: Vec<(&str, &[u8])> = PACK_FILES.to_vec();
    let with = |change: fn(&mut ExtensionManifest)| {
        let mut changed = manifest();
        change(&mut changed);
        package(&changed, &good)
    };
    let extra = |name: &str| {
        let mut files = good.clone();
        files.push((name, b"x".as_slice()));
        package(&manifest(), &files)
    };
    let linked = {
        let bytes = serde_json::to_vec(&manifest()).unwrap();
        let mut entries = vec![(MANIFEST_NAME, bytes.as_slice())];
        entries.extend_from_slice(&good);
        zip_with(&entries, |zip| {
            zip.add_symlink("link", "target", SimpleFileOptions::default())
                .unwrap();
        })
    };
    use ExtensionError as E;
    let integrity: Check = |e| matches!(e, E::Integrity { .. });
    let bad: Check = |e| matches!(e, E::BadArchive(_));
    let cases: Vec<(Vec<u8>, &str, Check)> = vec![
        (
            package(&manifest(), &[(PACK_FILES[0].0, b"emulatoR")]),
            "has been changed",
            integrity,
        ),
        (
            package(&manifest(), &[(PACK_FILES[0].0, &[0; 64])]),
            "larger than listed",
            integrity,
        ),
        (package(&manifest(), &[]), "file not found", integrity),
        (extra("../escaped"), "not listed", bad),
        (extra("/absolute"), "not listed", bad),
        (extra("files/more.dll"), "not listed", bad),
        (linked, "is a link", bad),
        (
            with(|m| m.platforms = vec!["linux".into()]),
            "not made for windows",
            |e| matches!(e, E::WrongPlatform { .. }),
        ),
        (
            with(|m| m.files[0].size = crate::load::MAX_TOTAL_BYTES + 1),
            "more than 5000 files or 2 GiB",
            |e| matches!(e, E::TooLarge(_)),
        ),
        (zip_with(&good, |_| {}), "at its root", bad),
        (b"not a zip".to_vec(), "can't be installed", bad),
    ];

    for (asset, reason, kind) in cases {
        let fixture = Fixture::new();
        let source = released("1.0.0", 1, asset);
        let error = add(&fixture, &source, &request("o/r", None)).unwrap_err();
        assert!(error.to_string().contains(reason), "{reason}: {error}");
        assert!(kind(&error), "{reason}: {error:?}");
        nothing_installed(&fixture, "pack");
        assert!(!fixture.dir.path().join("escaped").exists());
    }
}

#[test]
fn another_source_is_never_replaced() {
    let fixture = Fixture::new();
    let source = released("1.0.0", 1, data("1.0.0"));
    source.publish("x/y", "1.0.0", 1, &[(WINDOWS_ASSET, data("1.0.0"))]);
    let conflicts = |repo| {
        let added = add(&fixture, &source, &request(repo, None));
        matches!(added, Err(ExtensionError::SourceConflict(_)))
    };

    install(&fixture.root, &listed("Data"), LISTED_FILES);
    fixture.reload();
    assert!(conflicts("o/r"));

    // A record with nothing on disk doesn't stand in the way.
    fs::remove_dir_all(fixture.root.join("Data")).unwrap();
    fixture.reload();
    let record = add(&fixture, &source, &request("o/r", None)).unwrap();
    assert_eq!(record.id, "data");
    assert_eq!(fixture.manager.list().unwrap().len(), 1);
    assert!(conflicts("x/y"));
    assert_eq!(fixture.record("data").source_key, "github:o/r");
}

/// Windows refuses to move a folder with an open file in it.
#[cfg(windows)]
#[test]
fn files_in_use_leave_everything_as_it_was() {
    use std::os::windows::fs::OpenOptionsExt;

    let fixture = Fixture::new();
    let source = released("1.0.0", 1, data("1.0.0"));
    add(&fixture, &source, &request("o/r", None)).unwrap();
    let before = fixture.record("data");
    let origin = fixture.manager.store.extension_origin("data").unwrap();
    source.publish("o/r", "2.0.0", 2, &[(WINDOWS_ASSET, data("2.0.0"))]);

    let fetched = fixture
        .manager
        .fetch(&source, &request("o/r", None), &AtomicBool::new(false))
        .unwrap();
    let held = fixture.root.join("data/1.0.0").join(LISTED_FILES[0].0);
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(held)
        .unwrap();
    let error = fixture.manager.commit(fetched, at(10)).unwrap_err();
    drop(held);

    assert!(matches!(error, ExtensionError::InUse(_)), "{error}");
    assert_eq!(fixture.record("data"), before);
    let stored = fixture.manager.store.extension_origin("data").unwrap();
    assert_eq!(stored, origin);
    assert!(fixture.root.join("data/1.0.0").is_dir());
    assert!(!fixture.root.join("data/2.0.0").exists());
}

#[test]
fn abandoned_downloads_are_cleared_and_a_request_hides_its_token() {
    let fixture = Fixture::new();
    write(&fixture.root.join(".incoming/left/asset.zip"), b"x");
    fixture.manager.clean_incoming().unwrap();
    assert!(!fixture.root.join(".incoming").exists());
    fixture.manager.clean_incoming().unwrap();

    let mut secret = request("o/r", None);
    secret.token = ReleaseToken::parse(Some("ghp_secret".into())).unwrap();
    assert!(!format!("{secret:?}").contains("secret"));
}
