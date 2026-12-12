use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use crate::error::at;
use crate::paths::entry_metadata;
use crate::{FsError, Result};

/// Size and BLAKE3 hex of a file, read in blocks.
pub fn hash_file(path: &Path) -> Result<(u64, String)> {
    let mut file = File::open(path).map_err(at(path))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                hasher.update(&buffer[..read]);
                size += read as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(at(path)(e)),
        }
    }
    Ok((size, hasher.finalize().to_hex().to_string()))
}

pub fn hash_bytes(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Size and hash of the file at `path`, or `None` when there is none.
pub(crate) fn current_hash(root: &Path, path: &str) -> Result<Option<(u64, String)>> {
    let full = root.join(path);
    match entry_metadata(&full)? {
        None => Ok(None),
        Some(metadata) if metadata.is_file() => hash_file(&full).map(Some),
        Some(_) => Err(FsError::TargetBlocked(full)),
    }
}
