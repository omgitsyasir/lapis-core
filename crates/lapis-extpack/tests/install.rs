#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use chrono::Utc;
use lapis_domain::Os;
use lapis_extensions::{ExtensionManager, InstallRequest, RepoRef};
use lapis_store::Store;
use support::*;

#[test]
fn a_packed_zip_installs_through_the_release_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = staging(dir.path());
    let packed = pack(dir.path(), &root, &[], "windows", "out");
    assert!(packed.status.success(), "{}", stderr(&packed));
    let source = OneZip {
        name: "lapis-extension-windows.zip".into(),
        bytes: fs::read(zip_path(&dir.path().join("out"), "windows")).unwrap(),
    };

    let extensions = dir.path().join("extensions");
    let manager = ExtensionManager::new(
        Arc::new(Store::open_in_memory().unwrap()),
        vec![extensions.clone()],
        Os::Windows,
    );
    let request = InstallRequest {
        repo: RepoRef::parse("owner/repo").unwrap(),
        tag: Some("v1.0.0".into()),
        tag_prefix: None,
        asset_pattern: None,
        token: None,
    };
    let fetched = manager
        .fetch(&source, &request, &AtomicBool::new(false))
        .unwrap();
    let installed = manager.commit(fetched, Utc::now()).unwrap();

    assert_eq!(installed.id, "test.ext");
    assert_eq!(installed.publisher_key, Some(public_key(&SEED)));
    let folder = extensions.join("test.ext").join("0.0.1");
    for (path, original) in [(ENTRY, "bin/sidecar"), (DATA, "data/sub/readme.txt")] {
        let found = fs::read(folder.join(path)).unwrap();
        assert_eq!(found, fs::read(root.join(original)).unwrap());
    }
}
