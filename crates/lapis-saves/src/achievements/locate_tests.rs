use std::fs;
use std::path::Path;

use lapis_domain::{Os, Runtime};

use super::*;
use crate::{HostEnv, StoreUsers};

fn context(install: &Path) -> ResolveContext {
    ResolveContext {
        env: HostEnv::new(Os::Linux, "/home/me"),
        runtime: Runtime::Native,
        install_dir: install.to_path_buf(),
        prefix: None,
        users: StoreUsers::default(),
    }
}

fn touch(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"{}").unwrap();
}

#[test]
fn wildcard_segments_match_one_level_each() {
    let dir = tempfile::tempdir().unwrap();
    let saves = dir.path().join("saves");
    touch(&saves.join("111").join("achievements.json"));
    touch(&saves.join("222").join("achievements.json"));
    touch(&saves.join("222").join("other.json"));
    touch(&saves.join("333").join("deeper").join("achievements.json"));
    fs::create_dir_all(saves.join("444").join("achievements.json")).unwrap();

    let found = match_source_files(
        &context(dir.path()),
        "{InstallDir}/saves/*/achievements.json",
    )
    .unwrap();

    assert_eq!(
        found,
        vec![
            saves.join("111").join("achievements.json"),
            saves.join("222").join("achievements.json"),
        ]
    );
}

#[test]
fn the_last_segment_may_hold_the_wildcard() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("stats").join("a.ini"));
    touch(&dir.path().join("stats").join("b.txt"));
    fs::create_dir_all(dir.path().join("stats").join("c.ini")).unwrap();

    let found = match_source_files(&context(dir.path()), "{InstallDir}\\stats\\?.ini").unwrap();

    assert_eq!(found, vec![dir.path().join("stats").join("a.ini")]);
}

#[test]
fn a_missing_folder_gives_nothing() {
    let dir = tempfile::tempdir().unwrap();

    let found = match_source_files(&context(dir.path()), "{InstallDir}/nope/*/x.ini").unwrap();

    assert!(found.is_empty());
}

#[test]
fn a_plain_path_is_matched_only_when_it_is_a_file() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("a.json"));
    fs::create_dir_all(dir.path().join("b.json")).unwrap();
    let ctx = context(dir.path());

    let file = match_source_files(&ctx, "{InstallDir}/a.json").unwrap();
    let folder = match_source_files(&ctx, "{InstallDir}/b.json").unwrap();

    assert_eq!(file, vec![dir.path().join("a.json")]);
    assert!(folder.is_empty());
}

#[test]
fn matches_are_capped() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..(MAX_MATCHED_FILES + 6) {
        touch(&dir.path().join(format!("f{i:03}.ini")));
    }

    let found = match_source_files(&context(dir.path()), "{InstallDir}/*.ini").unwrap();

    assert_eq!(found.len(), MAX_MATCHED_FILES);
    assert_eq!(found[0], dir.path().join("f000.ini"));
}

#[test]
fn an_unknown_variable_is_unresolved() {
    let dir = tempfile::tempdir().unwrap();

    let error = match_source_files(&context(dir.path()), "%NOPE%/*/x.ini").unwrap_err();

    assert!(matches!(error, LocateError::Unresolved(_)));
}
