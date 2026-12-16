use std::fs;
use std::path::Path;

use super::{is_source, sources};

#[test]
fn sibling_tests_and_other_files_are_skipped() {
    assert!(is_source("engine.rs"));
    assert!(!is_source("engine_tests.rs"));
    assert!(!is_source("README.md"));
}

fn put(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn files_no_mod_reaches_are_reported_in_crates_and_xtask() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "crates/one/src/lib.rs", "mod used;\n");
    put(root, "crates/one/src/used.rs", "");
    put(root, "crates/one/src/forgotten.rs", "");
    put(root, "crates/one/src/forgotten_tests.rs", "");
    put(root, "crates/one/tests/it.rs", "");
    put(root, "xtask/tool/src/main.rs", "");
    put(root, "xtask/tool/src/stray.rs", "");
    let found = sources(root).unwrap();
    let rel = |paths: &[std::path::PathBuf]| -> Vec<String> {
        paths
            .iter()
            .map(|p| {
                p.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    };
    assert_eq!(
        rel(&found.built),
        [
            "crates/one/src/lib.rs",
            "crates/one/src/used.rs",
            "xtask/tool/src/main.rs"
        ]
    );
    assert_eq!(
        rel(&found.unreached),
        [
            "crates/one/src/forgotten.rs",
            "crates/one/src/forgotten_tests.rs",
            "xtask/tool/src/stray.rs",
        ]
    );
}
