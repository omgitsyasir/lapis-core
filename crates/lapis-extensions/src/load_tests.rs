use std::fs;

use super::*;
use crate::test_support::{PRESET_FILES, at, install, preset, write};

fn scan(roots: &[PathBuf]) -> Discovery {
    discover(roots, Os::Windows, at(1))
}

fn loaded(found: &Discovery) -> Vec<String> {
    found
        .packages
        .iter()
        .map(|p| format!("{}@{}", p.manifest.id, p.manifest.version))
        .collect()
}

#[test]
fn picks_the_highest_good_version_by_semver() {
    let dir = tempfile::tempdir().unwrap();
    for version in ["1.9.0", "1.10.0", "1.10.0-beta", "nightly"] {
        let mut manifest = preset("a");
        manifest.version = version.into();
        install(dir.path(), &manifest, PRESET_FILES);
    }
    write(&dir.path().join("a/2.0.0").join(MANIFEST_NAME), b"{");
    write(&dir.path().join(".staging/1").join(MANIFEST_NAME), b"{");

    let found = scan(&[dir.path().to_path_buf()]);
    assert_eq!(loaded(&found), ["a@1.10.0"]);
    assert_eq!(found.errors.len(), 1);
    assert_eq!(found.errors[0].extension_id, None);
}

#[test]
fn an_earlier_root_wins_and_missing_roots_are_empty() {
    let dir = tempfile::tempdir().unwrap();
    let (user, bundled) = (dir.path().join("user"), dir.path().join("bundled"));
    install(&user, &preset("a"), PRESET_FILES);
    let mut newer = preset("A");
    newer.version = "9.0.0".into();
    install(&bundled, &newer, PRESET_FILES);

    let found = scan(&[dir.path().join("nowhere"), user, bundled]);
    assert_eq!(loaded(&found), ["a@1.0.0"]);
    assert!(found.errors[0].message.starts_with("duplicate"));
}

#[test]
fn refuses_wrong_names_platforms_and_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let renamed = install(dir.path(), &preset("a"), PRESET_FILES);
    fs::rename(&renamed, renamed.with_file_name("9.9.9")).unwrap();

    let mut linux = preset("b");
    linux.platforms = vec!["linux".into()];
    install(dir.path(), &linux, PRESET_FILES);

    let mut huge = preset("c");
    huge.files[0].size = MAX_TOTAL_BYTES + 1;
    install(dir.path(), &huge, PRESET_FILES);

    let padded = vec![b' '; MAX_MANIFEST_BYTES as usize + 1];
    write(&dir.path().join("d/1.0.0").join(MANIFEST_NAME), &padded);

    let found = scan(&[dir.path().to_path_buf()]);
    assert!(found.packages.is_empty());
    assert_eq!(found.errors.len(), 4);
}
