//! The folders a sidecar and the engine pass blob files through
//! (`protocol/v1/lapis-sync.md` §6.4): `<extension data>/.lapis/staging/<remoteId>/up/` for
//! blobs the sidecar uploads and `down/` for those it downloads. The engine never reads or
//! writes outside them on a sidecar's say-so.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use std::sync::Arc;

use crate::engine::Inner;

const UP: &str = "up";
const DOWN: &str = "down";

/// Why a file a sidecar delivered was not taken.
#[derive(Debug, thiserror::Error)]
pub(crate) enum StagingError {
    #[error("the delivered file is not a regular file")]
    NotRegular,
    #[error("the delivered file has {0} bytes, over the limit")]
    TooLarge(u64),
    #[error("the delivered file could not be moved: {0}")]
    Io(#[from] io::Error),
}

/// The folder of one instance.
pub(crate) fn root(inner: &Inner, extension_id: &str, remote_id: &str) -> PathBuf {
    let data = inner.sidecars.extension_data_dir(extension_id);
    data.join(".lapis").join("staging").join(remote_id)
}

/// Empties both folders and makes sure they exist. Blocking.
pub(crate) fn clear(root: &Path) -> io::Result<()> {
    for name in [UP, DOWN] {
        let folder = root.join(name);
        match fs::remove_dir_all(&folder) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        fs::create_dir_all(&folder)?;
    }
    Ok(())
}

/// Empties the folders of the instance after a pass; nothing for a transport no process serves.
pub(crate) async fn clear_instance(inner: &Arc<Inner>, remote_id: &str) {
    let Some(instance) = inner.remotes.instance(remote_id) else {
        return;
    };
    let root = root(inner, &instance.extension(), remote_id);
    // Only tidying: the next start empties the folders too.
    let _ = crate::blocking_count::spawn(move || clear(&root)).await;
}

/// Removes the instance's whole folder. Blocking.
pub(crate) fn remove(root: &Path) {
    // Only tidying: a start empties it again.
    let _ = fs::remove_dir_all(root);
}

/// Puts `source` (a blob of the store) in `up/` as `hash`: a hard link, else a copy.
/// Returns the staged path. Blocking.
pub(crate) fn stage_up(root: &Path, source: &Path, hash: &str) -> io::Result<PathBuf> {
    let folder = root.join(UP);
    fs::create_dir_all(&folder)?;
    let staged = folder.join(hash);
    match fs::remove_file(&staged) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    if fs::hard_link(source, &staged).is_err() {
        fs::copy(source, &staged)?;
    }
    Ok(staged)
}

/// A name in `down/` that does not exist yet. Blocking.
pub(crate) fn down_path(root: &Path) -> io::Result<PathBuf> {
    let folder = root.join(DOWN);
    fs::create_dir_all(&folder)?;
    Ok(folder.join(Uuid::new_v4().to_string()))
}

/// Moves the file a sidecar wrote at `staged` to `dest`, after checking it is a regular file
/// (no link, no junction) of at most `limit` bytes. Whatever it is, `staged` is gone after.
/// Blocking.
pub(crate) fn take_down(staged: &Path, dest: &Path, limit: u64) -> Result<u64, StagingError> {
    let checked = check(staged, limit);
    let size = match checked {
        Ok(size) => size,
        Err(error) => {
            remove_any(staged);
            return Err(error);
        }
    };
    if fs::rename(staged, dest).is_err() {
        // Another volume.
        let copied = fs::copy(staged, dest);
        let _ = fs::remove_file(staged);
        copied?;
    }
    Ok(size)
}

/// Deletes whatever is at `path`: a file, a link, or a folder with its contents.
fn remove_any(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    // Nothing more can be done about what refuses to go; the next start empties the folder.
    let _ = match meta.file_type().is_dir() {
        true => fs::remove_dir_all(path),
        false => fs::remove_file(path).or_else(|_| fs::remove_dir(path)),
    };
}

fn check(staged: &Path, limit: u64) -> Result<u64, StagingError> {
    let meta = fs::symlink_metadata(staged)?;
    if !meta.file_type().is_file() {
        return Err(StagingError::NotRegular);
    }
    if meta.len() > limit {
        return Err(StagingError::TooLarge(meta.len()));
    }
    Ok(meta.len())
}

#[cfg(test)]
#[path = "remote_staging_tests.rs"]
mod tests;
