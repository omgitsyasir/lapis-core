//! User media and the blob store (`protocol/v1/lapis-sync.md` §4): copies made before blob
//! references existed are adopted, and files that arrived as references are written from the
//! blob store once the blob is there.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path};

use lapis_domain::is_blob_hex;
use lapis_fs::{BlobStore, copy_atomic, hash_file, remove_file_if_exists};
use lapis_store::Store;

use crate::Result;
use crate::error::LibraryError;
use crate::media::MEDIA_FOLDER;

/// A path under the media folder that stays inside it.
fn plain(path: &str) -> bool {
    Path::new(path)
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
}

/// The blob a copy is named after: `<hex>.<ext>`.
fn blob_of(path: &str) -> Option<&str> {
    let name = path.rsplit('/').next()?;
    let (blob, _) = name.split_once('.')?;
    is_blob_hex(blob).then_some(blob)
}

/// Puts every `Local` override's file into the blob store and records the sizes of those that
/// had none, so they travel as blob references. A file that is not there is skipped. Returns
/// how many overrides were adopted.
pub(crate) fn adopt_media(store: &Store, data_dir: &Path) -> Result<u32> {
    let blobs = BlobStore::in_data_dir(data_dir);
    let root = data_dir.join(MEDIA_FOLDER);
    let mut sizes = BTreeMap::new();
    let mut adopted = 0;
    for (_, path, size) in store.local_media()? {
        let file = root.join(&path);
        if !plain(&path) || !fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
            continue;
        }
        let (_, found) = blobs.put_file(&file).map_err(LibraryError::from)?;
        adopted += 1;
        if size.is_none() {
            sizes.insert(path, found);
        }
    }
    if !sizes.is_empty() {
        store.set_media_sizes(&sizes)?;
    }
    Ok(adopted)
}

/// Writes the file of every `Local` override that is missing, from the blob store. Returns
/// `(written, missing)`: a blob that is not in the store (a later fetch brings it), or that
/// fails its check, counts as missing.
pub(crate) fn materialize_media(store: &Store, data_dir: &Path) -> Result<(u32, u32)> {
    let blobs = BlobStore::in_data_dir(data_dir);
    let root = data_dir.join(MEDIA_FOLDER);
    let (mut written, mut missing) = (0, 0);
    let mut seen = std::collections::BTreeSet::new();
    for (_, path, _) in store.local_media()? {
        let Some(blob) = blob_of(&path).filter(|_| plain(&path)) else {
            continue;
        };
        let target = root.join(&path);
        if !seen.insert(path.clone()) || fs::symlink_metadata(&target).is_ok() {
            continue;
        }
        if !blobs.contains(blob) {
            missing += 1;
            continue;
        }
        let source = blobs.path(blob).map_err(LibraryError::from)?;
        copy_atomic(&source, &target).map_err(LibraryError::from)?;
        if hash_file(&target).map_err(LibraryError::from)?.1 == blob {
            written += 1;
        } else {
            remove_file_if_exists(&target).map_err(LibraryError::from)?;
            missing += 1;
        }
    }
    Ok((written, missing))
}

#[cfg(test)]
#[path = "media_blobs_tests.rs"]
mod tests;
