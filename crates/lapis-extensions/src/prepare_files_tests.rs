use std::fs;
use std::path::Path;

use tempfile::TempDir;

use super::*;
use crate::test_support::write;

fn staged(files: &[(&str, &[u8])]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, bytes) in files {
        write(&dir.path().join(path), bytes);
    }
    dir
}

fn collect(staging: &Path, dirs: &[&str], files: &[&str], limit: u64) -> Result<Vec<PreparedFile>> {
    let dirs: Vec<String> = dirs.iter().map(|d| (*d).to_owned()).collect();
    let files: Vec<String> = files.iter().map(|f| (*f).to_owned()).collect();
    collect_prepared(staging, &dirs, &files, limit)
}

fn refused(staging: &Path, dirs: &[&str], files: &[&str]) -> String {
    match collect(staging, dirs, files, MAX_PREPARED_BYTES) {
        Err(ExtensionError::PrepareFailed(reason)) => reason,
        other => panic!("{other:?}"),
    }
}

#[test]
fn files_under_a_target_dir_are_collected_with_their_hashes() {
    let dir = staged(&[("Bin/settings/a.json", b"{}"), ("bin/root.txt", b"480")]);
    let found = collect(
        dir.path(),
        &["bin"],
        &["Bin/settings/a.json", "bin/root.txt"],
        MAX_PREPARED_BYTES,
    )
    .unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].path, "Bin/settings/a.json");
    assert_eq!(found[1].size, 3);
    assert_eq!(found[1].blake3, lapis_fs::hash_bytes(b"480"));
    assert_eq!(found[1].source, dir.path().join("bin/root.txt"));
    // The install root as a target dir takes every path.
    collect(dir.path(), &[""], &["bin/root.txt"], 3).unwrap();
}

#[test]
fn unsafe_or_misplaced_paths_are_refused() {
    let dir = staged(&[
        ("bin/a.txt", b"a"),
        ("other/b.txt", b"b"),
        (".lapis-vanilla/c.txt", b"c"),
        ("binary/d.txt", b"d"),
    ]);
    let cases: [(&[&str], &[&str]); 8] = [
        (&["bin"], &["other/b.txt"]),
        (&["bin"], &["binary/d.txt"]),
        (&["bin"], &["bin/../other/b.txt"]),
        (&["bin"], &["/bin/a.txt"]),
        (&[""], &["C:/bin/a.txt"]),
        (&[""], &[".lapis-vanilla/c.txt"]),
        (&["bin"], &["bin/missing.txt"]),
        (&["bin"], &["bin/a.txt", "BIN/A.TXT"]),
    ];
    for (dirs, files) in cases {
        let reason = refused(dir.path(), dirs, files);
        assert!(reason.contains("returned file"), "{files:?}: {reason}");
    }
    // A folder named like a file is no file.
    fs::create_dir_all(dir.path().join("bin/folder")).unwrap();
    refused(dir.path(), &["bin"], &["bin/folder"]);
}

#[cfg(unix)]
fn link(target: &Path, link: &Path) -> bool {
    std::os::unix::fs::symlink(target, link).is_ok()
}

#[cfg(windows)]
fn link(target: &Path, link: &Path) -> bool {
    if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, link).is_ok()
    } else {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }
}

#[test]
fn links_out_of_staging_are_refused() {
    let outside = staged(&[("secret.txt", b"secret"), ("dir/x.txt", b"x")]);
    let dir = staged(&[("bin/a.txt", b"a")]);
    // Links need a privilege on Windows; without it there's nothing to test.
    if !link(
        &outside.path().join("secret.txt"),
        &dir.path().join("bin/s.txt"),
    ) {
        return;
    }
    refused(dir.path(), &["bin"], &["bin/s.txt"]);
    if link(&outside.path().join("dir"), &dir.path().join("bin/linked")) {
        refused(dir.path(), &["bin"], &["bin/linked/x.txt"]);
    }
}

#[test]
fn the_total_size_is_capped_before_anything_is_read() {
    assert_eq!(MAX_PREPARED_BYTES, 1024 * 1024 * 1024);
    let dir = staged(&[("bin/a", b"12345"), ("bin/b", b"678")]);
    let files = ["bin/a", "bin/b"];
    collect(dir.path(), &["bin"], &files, 8).unwrap();
    match collect(dir.path(), &["bin"], &files, 7) {
        Err(ExtensionError::PrepareTooLarge { bytes, limit }) => {
            assert_eq!((bytes, limit), (8, 7));
        }
        other => panic!("{other:?}"),
    }
}
