//! Lists the non-test Rust sources of every workspace crate.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::CheckError;

/// Directories that only hold tests, benches or examples.
const SKIPPED_DIRS: [&str; 3] = ["tests", "benches", "examples"];

/// `crates/*/src/**/*.rs` under `root`, without `*_tests.rs`, sorted.
pub fn crate_sources(root: &Path) -> Result<Vec<PathBuf>, CheckError> {
    let mut files = Vec::new();
    for krate in read_dir(&root.join("crates"))? {
        let src = krate.join("src");
        if src.is_dir() {
            collect(&src, &mut files)?;
        }
    }
    files.sort();
    Ok(files)
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), CheckError> {
    for path in read_dir(dir)? {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_owned();
        if path.is_dir() {
            if !SKIPPED_DIRS.contains(&name.as_str()) {
                collect(&path, files)?;
            }
        } else if is_source(&name) {
            files.push(path);
        }
    }
    Ok(())
}

/// A `.rs` file that is not a sibling test file.
pub fn is_source(name: &str) -> bool {
    name.ends_with(".rs") && !name.ends_with("_tests.rs")
}

fn read_dir(dir: &Path) -> Result<Vec<PathBuf>, CheckError> {
    let read = |source| CheckError::Read {
        path: dir.to_path_buf(),
        source,
    };
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir).map_err(read)? {
        paths.push(entry.map_err(read)?.path());
    }
    paths.sort();
    Ok(paths)
}

#[cfg(test)]
#[path = "walk_tests.rs"]
mod walk_tests;
