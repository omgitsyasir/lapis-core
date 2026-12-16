//! Lists the Rust sources of every workspace crate: those the compiler builds, and those it
//! never sees because no `mod` reaches them.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::CheckError;
use crate::reach;

/// Directories that only hold tests, benches or examples (their own targets).
const SKIPPED_DIRS: [&str; 3] = ["tests", "benches", "examples"];

/// Folders whose subfolders are crates.
const CRATE_DIRS: [&str; 2] = ["crates", "xtask"];

#[derive(Debug, Default)]
pub struct Sources {
    /// Non-test sources reached from a crate root, sorted.
    pub built: Vec<PathBuf>,
    /// Every `.rs` file below a crate's `src` that no `mod` reaches, sorted.
    pub unreached: Vec<PathBuf>,
}

/// The sources of every crate in `crates/*` and `xtask/*` under `root`.
pub fn sources(root: &Path) -> Result<Sources, CheckError> {
    let mut found = Sources::default();
    for dir in CRATE_DIRS {
        let dir = root.join(dir);
        if !dir.is_dir() {
            continue;
        }
        for krate in read_dir(&dir)? {
            let src = krate.join("src");
            if src.is_dir() {
                crate_sources(&src, &mut found)?;
            }
        }
    }
    found.built.sort();
    found.unreached.sort();
    Ok(found)
}

fn crate_sources(src: &Path, found: &mut Sources) -> Result<(), CheckError> {
    let reached = reach::reached(&reach::roots(src))?;
    let mut files = Vec::new();
    collect(src, &mut files)?;
    for path in files {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if !reached.contains(&reach::normal(&path)) {
            found.unreached.push(path);
        } else if is_source(name) {
            found.built.push(path);
        }
    }
    Ok(())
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
        } else if name.ends_with(".rs") {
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
