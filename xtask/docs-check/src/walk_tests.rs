use super::is_source;

#[test]
fn sibling_tests_and_other_files_are_skipped() {
    assert!(is_source("engine.rs"));
    assert!(!is_source("engine_tests.rs"));
    assert!(!is_source("README.md"));
}
