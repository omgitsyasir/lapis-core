//! `lapis-docs-check [repo-root]`: compares `docs/reference/` with the public surface.
//!
//! Exits 1 when an item is missing from the docs, a heading names something that no longer
//! exists, a heading is repeated, a source or reference file could not be read or parsed, or a
//! `.rs` file below a crate's `src` is reached by no `mod` (so it is never built).

mod checks;
mod codes;
mod compare;
mod error;
mod headings;
mod reach;
mod settings;
mod surface;
mod syntax;
mod walk;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::checks::Check;
use crate::error::CheckError;
use crate::headings::{Heading, Scope};

fn main() -> ExitCode {
    let root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let checks = match checks::gather(&root) {
        Ok(checks) => checks,
        Err(error) => {
            eprintln!("docs-check: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut failed = match walk::sources(&root) {
        Ok(sources) => {
            for path in &sources.unreached {
                println!("unreached (no mod declares it): {}", path.display());
            }
            !sources.unreached.is_empty()
        }
        Err(error) => {
            eprintln!("docs-check: {error}");
            true
        }
    };
    let reference = root.join("docs/reference");
    let (mut missing, mut stale) = (0, 0);
    for check in &checks {
        // A file that can't be read counts as documenting nothing, so everything is missing.
        let found = read_headings(&reference, check).unwrap_or_else(|error| {
            eprintln!("docs-check: {error}");
            failed = true;
            Vec::new()
        });
        let diff = compare::check_headings(&check.expected, &found, check.scope);
        let place = place(check);
        for name in &diff.missing {
            println!("missing in {place}: {name}");
        }
        for name in &diff.stale {
            println!("stale in {place}: {name}");
        }
        for name in &diff.duplicates {
            println!("duplicate in {place}: {name}");
        }
        missing += diff.missing.len();
        stale += diff.stale.len();
        failed |= diff.failed();
    }
    println!("docs-check: {missing} missing, {stale} stale");
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// The headings of `check.file`, then of every `*.md` in `check.dir`, each file parsed alone.
fn read_headings(reference: &Path, check: &Check) -> Result<Vec<Heading>, CheckError> {
    let mut files = vec![reference.join(check.file)];
    if let Some(dir) = check.dir {
        let dir = reference.join(dir);
        let read = |source| CheckError::Read {
            path: dir.clone(),
            source,
        };
        let mut extra = Vec::new();
        for entry in fs::read_dir(&dir).map_err(read)? {
            let path = entry.map_err(read)?.path();
            if path.extension().is_some_and(|ext| ext == "md") {
                extra.push(path);
            }
        }
        extra.sort();
        files.extend(extra);
    }
    let mut headings = Vec::new();
    for path in files {
        let text = fs::read_to_string(&path).map_err(|source| CheckError::Read {
            path: path.clone(),
            source,
        })?;
        headings.extend(headings::parse(&text));
    }
    Ok(headings)
}

fn place(check: &Check) -> String {
    let dir = check
        .dir
        .map(|dir| format!(" + docs/reference/{dir}/"))
        .unwrap_or_default();
    match check.scope {
        Scope::Any => format!("docs/reference/{}{dir}", check.file),
        Scope::Section(section) => format!("docs/reference/{}{dir} (## {section})", check.file),
    }
}
