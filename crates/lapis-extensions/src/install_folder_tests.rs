use std::fs;
use std::path::PathBuf;

use lapis_domain::{ExtensionManifest, ExtensionSource, InstalledExtension};

use crate::release::tests::package;
use crate::test_support::{Fixture, LISTED_FILES, at, install, listed, write};
use crate::{ExtensionError, MANIFEST_NAME, Result};

/// An unpacked package outside the extension folders; returns its version folder.
fn unpacked(fixture: &Fixture, manifest: &ExtensionManifest) -> PathBuf {
    install(&fixture.dir.path().join("src"), manifest, LISTED_FILES)
}

fn add(fixture: &Fixture, folder: &std::path::Path) -> Result<InstalledExtension> {
    let fetched = fixture.manager.fetch_folder(folder)?;
    fixture.manager.commit(fetched, at(9))
}

fn nothing_installed(fixture: &Fixture) {
    assert!(fixture.manager.list().unwrap().is_empty());
    let incoming = fs::read_dir(fixture.root.join(".incoming"));
    assert_eq!(incoming.map(Iterator::count).unwrap_or(0), 0);
}

#[test]
fn a_package_folder_installs_disabled_as_a_folder_source() {
    let fixture = Fixture::new();
    let folder = unpacked(&fixture, &listed("data"));
    let record = add(&fixture, &folder).unwrap();
    assert_eq!(record.source, ExtensionSource::Folder);
    assert!(!record.enabled);
    assert_eq!(record.problem, None);
    assert!(
        fixture
            .root
            .join("data/1.0.0")
            .join(MANIFEST_NAME)
            .is_file()
    );
    // The source folder is copied, not moved.
    assert!(folder.join(MANIFEST_NAME).is_file());
}

#[test]
fn a_bad_folder_installs_nothing() {
    type Check = fn(&ExtensionError) -> bool;
    type Breaker = fn(&std::path::Path);
    let cases: [(Breaker, Check); 4] = [
        (
            |f| fs::remove_file(f.join(MANIFEST_NAME)).unwrap(),
            |e| matches!(e, ExtensionError::InvalidManifest(_)),
        ),
        (
            |f| write(&f.join(LISTED_FILES[0].0), b"{x"),
            |e| matches!(e, ExtensionError::Integrity { .. }),
        ),
        (
            |f| write(&f.join("extra.txt"), b"x"),
            |e| matches!(e, ExtensionError::Integrity { .. }),
        ),
        (
            |f| {
                let mut linux = listed("data");
                linux.platforms = vec!["linux".into()];
                write(&f.join(MANIFEST_NAME), &serde_json::to_vec(&linux).unwrap());
            },
            |e| matches!(e, ExtensionError::WrongPlatform { .. }),
        ),
    ];
    for (index, (breaker, expected)) in cases.into_iter().enumerate() {
        let fixture = Fixture::new();
        let folder = unpacked(&fixture, &listed("data"));
        breaker(&folder);
        let error = add(&fixture, &folder).unwrap_err();
        assert!(expected(&error), "case {index}: {error}");
        nothing_installed(&fixture);
    }
}

#[test]
fn a_file_or_a_removed_kind_is_refused() {
    let fixture = Fixture::new();
    let folder = unpacked(&fixture, &listed("data"));
    let error = add(&fixture, &folder.join(MANIFEST_NAME)).unwrap_err();
    assert!(matches!(error, ExtensionError::BadArchive(_)), "{error}");

    let mut preset = serde_json::to_value(listed("data")).unwrap();
    preset["kind"] = "Preset".into();
    write(
        &folder.join(MANIFEST_NAME),
        &serde_json::to_vec(&preset).unwrap(),
    );
    let error = add(&fixture, &folder).unwrap_err();
    assert!(
        matches!(&error, ExtensionError::UnsupportedKind { kind } if kind == "Preset"),
        "{error}"
    );
    nothing_installed(&fixture);
}

#[test]
fn a_linked_file_is_refused() {
    let fixture = Fixture::new();
    let folder = unpacked(&fixture, &listed("data"));
    let file = folder.join(LISTED_FILES[0].0);
    let target = fixture.dir.path().join("elsewhere.json");
    fs::write(&target, LISTED_FILES[0].1).unwrap();
    fs::remove_file(&file).unwrap();
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&target, &file).is_ok();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&target, &file).is_ok();
    if !made {
        return; // Windows without the right to make links.
    }
    let error = add(&fixture, &folder).unwrap_err();
    assert!(matches!(error, ExtensionError::Integrity { .. }), "{error}");
    nothing_installed(&fixture);
}

#[test]
fn a_folder_replaces_a_file_install_of_the_same_id() {
    let fixture = Fixture::new();
    let zip = fixture.dir.path().join("data.zip");
    fs::write(&zip, package(&listed("data"), LISTED_FILES)).unwrap();
    let fetched = fixture.manager.fetch_file(&zip).unwrap();
    assert_eq!(
        fixture.manager.commit(fetched, at(9)).unwrap().source,
        ExtensionSource::File
    );

    let mut newer = listed("data");
    newer.version = "2.0.0".into();
    let record = add(&fixture, &unpacked(&fixture, &newer)).unwrap();
    assert_eq!(record.version, "2.0.0");
    assert_eq!(record.source, ExtensionSource::Folder);
}
