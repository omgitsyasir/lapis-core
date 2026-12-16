//! The files a source pattern names: a fixed prefix resolved like a save path, then `*`/`?`
//! matched one folder level per segment. Blocking, bounded, never follows symlinks.

use std::fs;
use std::path::PathBuf;

use lapis_domain::glob_matches;

use crate::resolve::Resolver;
use crate::{ResolveContext, SavesError, SkipReason};

/// The most files one pattern yields.
pub const MAX_MATCHED_FILES: usize = 64;
/// The most folder entries one match reads; past it, what was found is returned.
pub const MAX_READ_ENTRIES: usize = 4096;

#[derive(Debug, thiserror::Error)]
pub enum LocateError {
    #[error("the path cannot be resolved here: {0:?}")]
    Unresolved(SkipReason),
    #[error(transparent)]
    Saves(#[from] SavesError),
}

fn has_wildcard(segment: &str) -> bool {
    segment.contains(['*', '?'])
}

/// The regular files `pattern` names, sorted, at most [`MAX_MATCHED_FILES`]. A missing folder
/// gives none.
pub fn match_source_files(
    ctx: &ResolveContext,
    pattern: &str,
) -> Result<Vec<PathBuf>, LocateError> {
    let resolver = Resolver::new(ctx)?;
    let text = pattern.replace('\\', "/");
    let segments: Vec<&str> = text.split('/').collect();
    let Some(first_wild) = segments.iter().position(|s| has_wildcard(s)) else {
        let location = resolver
            .location(&text, None, None)
            .map_err(LocateError::Unresolved)?;
        let is_file = fs::symlink_metadata(&location.path).is_ok_and(|m| m.is_file());
        return Ok(if is_file {
            vec![location.path]
        } else {
            Vec::new()
        });
    };
    let prefix = segments[..first_wild].join("/");
    let location = resolver
        .location(&prefix, None, None)
        .map_err(LocateError::Unresolved)?;
    let rest: Vec<&str> = segments[first_wild..]
        .iter()
        .copied()
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if rest.contains(&"..") {
        return Err(LocateError::Unresolved(SkipReason::Escapes));
    }
    let mut found = walk(location.path, &rest, location.ignore_case);
    found.sort();
    found.truncate(MAX_MATCHED_FILES);
    Ok(found)
}

/// Matches `segments` level by level below `base`; the last one names regular files.
fn walk(base: PathBuf, segments: &[&str], ignore_case: bool) -> Vec<PathBuf> {
    let mut current = vec![base];
    let mut budget = MAX_READ_ENTRIES;
    let mut exhausted = false;
    for (index, segment) in segments.iter().enumerate() {
        let last = index + 1 == segments.len();
        let mut next = Vec::new();
        'dirs: for dir in &current {
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if budget == 0 {
                    exhausted = true;
                    break 'dirs;
                }
                budget -= 1;
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                if !glob_matches(segment, &name, ignore_case) {
                    continue;
                }
                // `file_type` does not follow symlinks.
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if (last && kind.is_file()) || (!last && kind.is_dir()) {
                    next.push(entry.path());
                }
            }
        }
        current = next;
        if exhausted {
            if !last {
                // The walk stopped above the files: nothing found is a file yet.
                return Vec::new();
            }
            break;
        }
    }
    if segments.is_empty() {
        return Vec::new();
    }
    current
}

#[cfg(test)]
#[path = "locate_tests.rs"]
mod tests;
