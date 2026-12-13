//! Whether the actions an acquire delivery returns can be written to the game record: they
//! stay inside the install and the executable really is one of the delivered files. Checked
//! on the staged files, before anything is hashed or recorded.

use std::fs;
use std::path::Path;

use lapis_domain::LaunchAction;
use lapis_fs::safe_relative_path;

const MAX_ACTIONS: usize = 64;

/// `Err` holds the reason, for the player.
pub(crate) fn check_actions(staging: &Path, actions: &[LaunchAction]) -> Result<(), String> {
    if actions.len() > MAX_ACTIONS {
        return Err("the delivery has more than 64 actions".to_owned());
    }
    for action in actions {
        let name = &action.name;
        if !action.env.is_empty() {
            return Err(format!("action '{name}' sets environment variables"));
        }
        let outside = || format!("action '{name}' leads outside the install folder");
        let executable =
            safe_relative_path(without_dot(&action.executable)).map_err(|_| outside())?;
        if let Some(dir) = action.working_dir.as_deref() {
            working_dir(dir).map_err(|()| outside())?;
        }
        regular_file(staging, &executable)
            .map_err(|()| format!("the executable of action '{name}' is not a delivered file"))?;
    }
    Ok(())
}

fn without_dot(mut path: &str) -> &str {
    while let Some(rest) = path.strip_prefix("./").or_else(|| path.strip_prefix(".\\")) {
        path = rest;
    }
    path
}

/// Empty or `.` is the install folder, and a trailing separator changes nothing.
fn working_dir(dir: &str) -> Result<(), ()> {
    // A root is not an empty path.
    if dir.starts_with(['/', '\\']) {
        return Err(());
    }
    match without_dot(dir.trim_end_matches(['/', '\\'])) {
        "" | "." => Ok(()),
        dir => safe_relative_path(dir).map(drop).map_err(drop),
    }
}

/// Every part is looked at without following links; none may be one or be missing.
fn regular_file(staging: &Path, relative: &str) -> Result<(), ()> {
    let mut path = staging.to_path_buf();
    for part in relative.split(['/', '\\']) {
        path.push(part);
        let meta = fs::symlink_metadata(&path).map_err(drop)?;
        if meta.file_type().is_symlink() {
            return Err(());
        }
    }
    let meta = fs::symlink_metadata(&path).map_err(drop)?;
    if meta.is_file() { Ok(()) } else { Err(()) }
}

#[cfg(test)]
#[path = "delivery_check_tests.rs"]
mod tests;
