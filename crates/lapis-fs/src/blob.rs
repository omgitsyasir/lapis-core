//! The content-addressed blob store (`protocol/v1/lapis-sync.md` §4): files named by the
//! BLAKE3-256 of their content, written once and never changed. Every call blocks.
//!
//! ```text
//! <root>/<first 2 hex>/<64 hex>     content
//! <root>/.incoming/<uuid>           a blob being written: hashed, then renamed in
//! ```

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use uuid::Uuid;

use crate::atomic::remove_file_if_exists;
use crate::error::at;
use crate::hash::hash_file;
use crate::{FsError, Result};

pub(crate) const INCOMING: &str = ".incoming";
const BLOBS_FOLDER: &str = "blobs";

/// Whether `text` is a blob name: 64 lowercase hex digits.
pub fn is_blob_hex(text: &str) -> bool {
    lapis_domain::is_blob_hex(text)
}

#[derive(Debug, Clone)]
pub struct BlobStore {
    root: PathBuf,
}

impl BlobStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `<data_dir>/blobs`.
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self::new(data_dir.join(BLOBS_FOLDER))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where the blob is, or would be.
    pub fn path(&self, hex: &str) -> Result<PathBuf> {
        if !is_blob_hex(hex) {
            return Err(FsError::InvalidBlobName(hex.to_owned()));
        }
        Ok(self.root.join(&hex[..2]).join(hex))
    }

    /// A new path in `.incoming/` for a blob being written or received, to be handed to
    /// [`receive`](Self::receive).
    pub fn incoming_path(&self) -> Result<PathBuf> {
        let dir = self.root.join(INCOMING);
        fs::create_dir_all(&dir).map_err(at(&dir))?;
        Ok(dir.join(Uuid::new_v4().to_string()))
    }

    /// Whether a file of that name is there, intact or not.
    pub fn contains(&self, hex: &str) -> bool {
        self.path(hex).is_ok_and(|path| path.is_file())
    }

    /// Whether the blob is there and hashes to its name.
    pub fn verify(&self, hex: &str) -> Result<bool> {
        let path = self.path(hex)?;
        if !path.is_file() {
            return Ok(false);
        }
        Ok(hash_file(&path)?.1 == hex)
    }

    /// The blob's bytes, checked against its name.
    pub fn read_verified(&self, hex: &str) -> Result<Vec<u8>> {
        let path = self.path(hex)?;
        let bytes = fs::read(&path).map_err(at(&path))?;
        let actual = crate::hash::hash_bytes(&bytes);
        match actual == hex {
            true => Ok(bytes),
            false => Err(FsError::BlobCorrupt {
                expected: hex.to_owned(),
                actual,
            }),
        }
    }

    /// Stores a copy of the file and returns its hash and size. Hashed while it is written,
    /// so a file that changes meanwhile is stored as what was read.
    pub fn put_file(&self, source: &Path) -> Result<(String, u64)> {
        let mut file = File::open(source).map_err(at(source))?;
        self.put_reader(&mut file, source)
    }

    pub fn put_bytes(&self, bytes: &[u8]) -> Result<(String, u64)> {
        let mut bytes = bytes;
        self.put_reader(&mut bytes, Path::new("<memory>"))
    }

    fn put_reader(&self, from: &mut dyn Read, name: &Path) -> Result<(String, u64)> {
        let temp = self.incoming_path()?;
        let written = write_hashed(from, &temp, name);
        let (hex, size) = match written {
            Ok(done) => done,
            Err(error) => {
                let _ = fs::remove_file(&temp);
                return Err(error);
            }
        };
        self.settle(&temp, &hex)?;
        Ok((hex, size))
    }

    /// Takes in a blob that someone else wrote to `source` (normally in `.incoming/`): hashes
    /// it again and, when it is not `expected`, deletes it and fails with
    /// [`FsError::BlobCorrupt`]. Returns its size.
    pub fn receive(&self, source: &Path, expected: &str) -> Result<u64> {
        self.path(expected)?;
        let (size, actual) = hash_file(source)?;
        if actual != expected {
            remove_file_if_exists(source)?;
            return Err(FsError::BlobCorrupt {
                expected: expected.to_owned(),
                actual,
            });
        }
        self.settle(source, expected)?;
        Ok(size)
    }

    /// Moves a file into the store as the blob `hex`, when it hashes to that name. False,
    /// leaving the file where it is, when it does not.
    pub fn adopt(&self, source: &Path, hex: &str) -> Result<bool> {
        self.path(hex)?;
        if hash_file(source)?.1 != hex {
            return Ok(false);
        }
        self.settle(source, hex)?;
        Ok(true)
    }

    /// Whether an intact blob of that name is there; its age starts over, so that the
    /// garbage collector leaves what is about to be used again. The age is refreshed before
    /// the content is checked: a sweep that already judged the blob old may still delete it,
    /// and then this says it is not there, so that the caller writes its own copy.
    pub fn keep(&self, hex: &str) -> Result<bool> {
        let path = self.path(hex)?;
        if !path.is_file() {
            return Ok(false);
        }
        #[cfg(test)]
        tests::between_decision_and_touch();
        if !touch(&path) {
            return Ok(false);
        }
        self.verify(hex)
    }

    /// `source` is verified to be the blob `hex`: it ends up in the store and is gone from
    /// where it was. An intact blob already there is kept, a damaged one replaced.
    fn settle(&self, source: &Path, hex: &str) -> Result<()> {
        if self.keep(hex)? {
            return remove_file_if_exists(source);
        }
        let target = self.path(hex)?;
        if let Some(shard) = target.parent() {
            fs::create_dir_all(shard).map_err(at(shard))?;
        }
        let Err(error) = fs::rename(source, &target) else {
            return Ok(());
        };
        // Someone else put it there first, or the file is on another volume.
        if self.verify(hex)? {
            return remove_file_if_exists(source);
        }
        let copy = self.incoming_path()?;
        let copied = fs::copy(source, &copy).and_then(|_| fs::rename(&copy, &target));
        match copied {
            Ok(()) => remove_file_if_exists(source),
            Err(_) => {
                let _ = fs::remove_file(&copy);
                Err(at(&target)(error))
            }
        }
    }
}

/// Starts the file's age over; false when that cannot be done, e.g. the file is gone.
fn touch(path: &Path) -> bool {
    OpenOptions::new()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()))
        .is_ok()
}

/// Copies `from` into a new file at `temp`, returning its hash and size.
fn write_hashed(from: &mut dyn Read, temp: &Path, name: &Path) -> Result<(String, u64)> {
    let mut out = File::create(temp).map_err(at(temp))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let read = match from.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(at(name)(e)),
        };
        hasher.update(&buffer[..read]);
        out.write_all(&buffer[..read]).map_err(at(temp))?;
        size += read as u64;
    }
    out.sync_all().map_err(at(temp))?;
    Ok((hasher.finalize().to_hex().to_string(), size))
}

#[cfg(test)]
#[path = "blob_tests.rs"]
mod tests;
