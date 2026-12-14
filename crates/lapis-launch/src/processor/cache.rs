//! The processed executables: `<data>/exe-cache/<sha256 of the original>/<toolId>/<exeName>`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lapis_fs::FsError;

/// Where cached results are, under the data folder.
const CACHE_FOLDER: &str = "exe-cache";

/// The folder of one original and one tool, or `None` when either would not be a plain
/// folder name: a hash is 64 lowercase hex digits and a tool id starts and ends with a
/// letter or digit, so nothing joined here can leave the cache.
pub(crate) fn cache_dir(data_dir: &Path, sha: &str, tool_id: &str) -> Option<PathBuf> {
    let sha_ok = sha.len() == 64 && sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let edge = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
    let id_ok = (1..=64).contains(&tool_id.len())
        && edge(tool_id.as_bytes().first())
        && edge(tool_id.as_bytes().last())
        && tool_id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b));
    (sha_ok && id_ok).then(|| data_dir.join(CACHE_FOLDER).join(sha).join(tool_id))
}

/// Stores `output` as the cached result `<dir>/<exe_name>` and returns where it is.
pub(crate) fn store(dir: &Path, exe_name: &str, output: &Path) -> Result<PathBuf, FsError> {
    let target = dir.join(exe_name);
    lapis_fs::copy_atomic(output, &target)?;
    Ok(target)
}

/// Removes the cache of one original and one tool, and nothing else. Whatever is not there
/// counts as removed; an invalid hash or id names nothing.
pub fn clear_exe_cache(data_dir: &Path, sha: &str, tool_id: &str) -> io::Result<()> {
    let Some(dir) = cache_dir(data_dir, sha, tool_id) else {
        return Ok(());
    };
    match fs::remove_dir_all(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    // The hash folder goes with its last tool; one that still holds another stays.
    if let Some(parent) = dir.parent() {
        let _ = fs::remove_dir(parent);
    }
    Ok(())
}
