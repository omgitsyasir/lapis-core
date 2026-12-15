use std::fs;

use lapis_domain::{ExtensionSource, InstalledExtension};

use crate::release::tests::package;
use crate::test_support::{Fixture, LISTED_FILES, at, install, listed};
use crate::{ExtensionError, ExtensionManager, Result};

fn add_file(fixture: &Fixture, id: &str) -> Result<InstalledExtension> {
    let zip = fixture.dir.path().join(format!("{id}.zip"));
    fs::write(&zip, package(&listed(id), LISTED_FILES)).unwrap();
    let fetched = fixture.manager.fetch_file(&zip)?;
    fixture.manager.commit(fetched, at(9))
}

#[test]
fn uninstalling_removes_the_folder_and_the_record() {
    let fixture = Fixture::new();
    add_file(&fixture, "data").unwrap();
    fixture.manager.uninstall("DATA", at(10)).unwrap();
    assert!(!fixture.root.join("data").exists());
    assert!(!fixture.root.join(".replaced/data").exists());
    assert!(fixture.manager.list().unwrap().is_empty());
    assert!(fixture.manager.errors().unwrap().is_empty());

    let error = fixture.manager.uninstall("data", at(11)).unwrap_err();
    assert!(matches!(error, ExtensionError::NotFound(_)), "{error}");
}

#[test]
fn a_bundled_extension_is_only_disabled() {
    let fixture = Fixture::new();
    let mut record = add_file(&fixture, "data").unwrap();
    record.source = ExtensionSource::Bundled;
    fixture.manager.store.save_extension(&record).unwrap();

    let error = fixture.manager.uninstall("data", at(10)).unwrap_err();
    assert!(matches!(error, ExtensionError::Bundled(_)), "{error}");
    assert!(fixture.root.join("data/1.0.0").is_dir());
    assert_eq!(fixture.record("data").source, ExtensionSource::Bundled);

    fixture.manager.set_enabled("data", true).unwrap();
    fixture.manager.set_enabled("data", false).unwrap();
    assert!(!fixture.record("data").enabled);
}

#[test]
fn a_package_outside_the_install_folder_is_left_alone() {
    let fixture = Fixture::new();
    let other = fixture.dir.path().join("other");
    let store = std::sync::Arc::clone(&fixture.manager.store);
    let manager = ExtensionManager::new(
        store,
        vec![fixture.root.clone(), other.clone()],
        lapis_domain::Os::Windows,
    );
    install(&other, &listed("data"), LISTED_FILES);
    manager.reload(at(1)).unwrap();

    let error = manager.uninstall("data", at(2)).unwrap_err();
    assert!(matches!(error, ExtensionError::NotUsable { .. }), "{error}");
    assert!(other.join("data/1.0.0").is_dir());
}

#[test]
fn a_record_whose_folder_is_gone_is_still_forgotten() {
    let fixture = Fixture::new();
    add_file(&fixture, "data").unwrap();
    fs::remove_dir_all(fixture.root.join("data")).unwrap();
    fixture.manager.uninstall("data", at(10)).unwrap();
    assert!(fixture.manager.list().unwrap().is_empty());
}
