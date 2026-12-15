use lapis_domain::{
    ExtensionKind, ExtensionLoadError, ExtensionSource, InstalledExtension, Permission,
};

use crate::Store;
use crate::test_support::at;

fn extension(id: &str) -> InstalledExtension {
    InstalledExtension {
        id: id.into(),
        version: "1.0.0".into(),
        kind: ExtensionKind::Companion,
        display_name: id.into(),
        enabled: true,
        is_executable: false,
        folder: format!("extensions/{id}/1.0.0"),
        source_key: "folder".into(),
        source: ExtensionSource::Folder,
        installed_at: at(1),
        provides: vec!["companion:hud".into()],
        permissions: vec![Permission::Network, Permission::GameFiles],
        problem: None,
    }
}

fn error(folder: &str) -> ExtensionLoadError {
    ExtensionLoadError {
        folder: folder.into(),
        extension_id: None,
        message: "broken".into(),
        recorded_at: at(2),
    }
}

#[test]
fn replaces_by_id_and_removes() {
    let store = Store::open_in_memory().unwrap();
    let mut record = extension("lapis.presets");
    store.save_extension(&record).unwrap();

    record.version = "1.1.0".into();
    record.enabled = false;
    record.problem = Some("broken".into());
    store.save_extension(&record).unwrap();

    assert_eq!(store.extensions().unwrap(), [record]);
    assert!(store.remove_extension("lapis.presets").unwrap());
    assert!(!store.remove_extension("lapis.presets").unwrap());
}

#[test]
fn every_source_round_trips() {
    let store = Store::open_in_memory().unwrap();
    for source in [
        ExtensionSource::Bundled,
        ExtensionSource::Github,
        ExtensionSource::File,
        ExtensionSource::Folder,
    ] {
        let mut record = extension("x");
        record.source = source;
        store.save_extension(&record).unwrap();
        assert_eq!(store.extensions().unwrap(), [record]);
    }
}

#[test]
fn a_scan_upserts_records_and_replaces_the_errors() {
    let store = Store::open_in_memory().unwrap();
    store
        .apply_extension_scan(&[extension("a")], &[error("x"), error("y")])
        .unwrap();
    store
        .apply_extension_scan(&[extension("b")], &[error("z")])
        .unwrap();

    assert_eq!(
        store.extensions().unwrap(),
        [extension("a"), extension("b")]
    );
    assert_eq!(store.extension_errors().unwrap(), [error("z")]);
}

#[test]
fn a_scan_that_fails_changes_nothing() {
    let store = Store::open_in_memory().unwrap();
    store
        .apply_extension_scan(&[extension("a")], &[error("x")])
        .unwrap();

    let mut changed = extension("a");
    changed.enabled = false;
    // The same folder twice breaks the primary key, after the other statements ran.
    let result = store.apply_extension_scan(&[changed, extension("b")], &[error("y"), error("y")]);

    assert!(result.is_err());
    assert_eq!(store.extensions().unwrap(), [extension("a")]);
    assert_eq!(store.extension_errors().unwrap(), [error("x")]);
}
