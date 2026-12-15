use std::fs;

use lapis_domain::{ExtensionSource, InstalledExtension};

use crate::release::tests::package;
use crate::test_support::{Fixture, LISTED_FILES, at, install, listed};
use crate::{ExtensionError, ExtensionManager, Result, SecretStore};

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

fn add_with_secret(fixture: &Fixture, id: &str) {
    let mut manifest = listed(id);
    manifest.config_schema = Some(serde_json::json!({"type": "object", "properties": {
        "key": {"type": "string", "format": "secret"}
    }}));
    let zip = fixture.dir.path().join(format!("{id}.zip"));
    fs::write(&zip, package(&manifest, LISTED_FILES)).unwrap();
    let fetched = fixture.manager.fetch_file(&zip).unwrap();
    fixture.manager.commit(fetched, at(9)).unwrap();
    let value = serde_json::json!({"key": format!("{id}-secret")});
    fixture.manager.set_extension_config(id, &value).unwrap();
}

#[test]
fn uninstalling_deletes_its_secrets_only() {
    let fixture = Fixture::new();
    add_with_secret(&fixture, "data");
    add_with_secret(&fixture, "keep");
    // An account no longer in the schema, which only listing finds.
    let secrets = &fixture.secrets;
    secrets.set("lapis-extension/data", "/old", "x").unwrap();

    fixture.manager.uninstall("data", at(10)).unwrap();
    assert_eq!(secrets.list("lapis-extension/data").unwrap(), Some(vec![]));
    let kept = secrets.get("lapis-extension/keep", "/key").unwrap();
    assert_eq!(kept.as_deref(), Some("keep-secret"));
    assert!(fixture.notices.0.lock().unwrap().is_empty());
}

#[test]
fn an_unavailable_keychain_still_uninstalls_with_a_warning() {
    let fixture = Fixture::new();
    add_with_secret(&fixture, "data");
    fixture.secrets.set_unavailable(true);

    fixture.manager.uninstall("data", at(10)).unwrap();
    assert!(fixture.manager.list().unwrap().is_empty());
    let notes = fixture.notices.0.lock().unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].1, crate::SECRET_STORE_UNAVAILABLE);
    assert!(!notes[0].2.contains("data-secret"));
}

#[test]
fn without_secret_fields_uninstalling_never_calls_the_keychain() {
    let fixture = Fixture::new();
    add_file(&fixture, "data").unwrap();
    fixture.secrets.set_unavailable(true);
    fixture.manager.uninstall("data", at(10)).unwrap();
    assert!(fixture.notices.0.lock().unwrap().is_empty());
}
