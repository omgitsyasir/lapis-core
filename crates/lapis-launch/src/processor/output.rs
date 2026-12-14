//! What a tool run turned out to be.

use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::glob_matches;

use crate::script_file::{TAIL_BYTES, tail};

/// The longest message a record keeps.
const MESSAGE_BYTES: usize = 4096;
const MAX_DEPTH: usize = 4;
const MAX_ENTRIES: usize = 1000;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ToolOutcome {
    /// The result is cached at this path.
    Applied(PathBuf),
    NotNeeded(String),
    Failed(String),
}

/// What the process did, before the work folder is read.
pub(crate) enum Exit {
    Code(i32),
    Signal,
    TimedOut(u64),
    CouldNotStart(String),
    Wait(String),
}

/// A failure message for `exit`, or `None` for a clean exit.
pub(crate) fn failure(exit: &Exit, stderr: &Path) -> Option<String> {
    let reason = match exit {
        Exit::Code(0) => return None,
        Exit::Code(code) => format!("exited with code {code}"),
        Exit::Signal => "ended by a signal".to_owned(),
        Exit::TimedOut(seconds) => return Some(format!("timed out after {seconds} s")),
        Exit::CouldNotStart(error) => return Some(format!("could not start: {error}")),
        Exit::Wait(error) => return Some(format!("could not be waited for: {error}")),
    };
    let stderr = tail(stderr, TAIL_BYTES);
    let stderr = stderr.trim();
    let message = if stderr.is_empty() {
        reason
    } else {
        format!("{reason}: {stderr}")
    };
    Some(cap(message))
}

fn cap(mut message: String) -> String {
    if message.len() > MESSAGE_BYTES {
        let mut end = MESSAGE_BYTES;
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        message.truncate(end);
    }
    message
}

/// The non-empty files of `work` that match `pattern` (`/`-separated, one glob per path
/// segment) and whose SHA-256 is not `source_sha`.
pub(crate) fn candidates(work: &Path, pattern: &str, source_sha: &str) -> Vec<PathBuf> {
    let wanted: Vec<&str> = pattern.split('/').collect();
    let mut files = Vec::new();
    let mut seen = 0;
    walk(work, &mut Vec::new(), &mut seen, &mut files);
    files
        .into_iter()
        .filter(|(parts, _)| matches(&wanted, parts))
        .map(|(_, path)| path)
        .filter(|path| {
            let sized = fs::metadata(path).is_ok_and(|m| m.len() > 0);
            sized && lapis_fs::sha256_file(path).is_ok_and(|sha| sha != source_sha)
        })
        .collect()
}

fn matches(pattern: &[&str], parts: &[String]) -> bool {
    pattern.len() == parts.len()
        && pattern
            .iter()
            .zip(parts)
            .all(|(glob, name)| glob_matches(glob, name, cfg!(windows)))
}

/// Regular files only: links are not followed, and a folder deeper than [`MAX_DEPTH`] or
/// past [`MAX_ENTRIES`] entries is not looked into.
fn walk(
    dir: &Path,
    parts: &mut Vec<String>,
    seen: &mut usize,
    files: &mut Vec<(Vec<String>, PathBuf)>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        *seen += 1;
        if *seen > MAX_ENTRIES {
            return;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        parts.push(name);
        if kind.is_file() {
            files.push((parts.clone(), entry.path()));
        } else if kind.is_dir() && parts.len() <= MAX_DEPTH {
            walk(&entry.path(), parts, seen, files);
        }
        parts.pop();
    }
}
