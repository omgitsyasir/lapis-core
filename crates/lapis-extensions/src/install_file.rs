//! Installing a package from a file on disk, such as one a friend sent. The archive
//! rules are those of a release asset; the result is committed the same way.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use lapis_domain::ExtensionSource;

use crate::install::Fetched;
use crate::unpack::{MAX_ARCHIVE_BYTES, Staging, unpack};
use crate::{ExtensionError, ExtensionManager, Result};

fn bad(reason: &str) -> ExtensionError {
    ExtensionError::BadArchive(reason.into())
}

/// Copies at most `limit` bytes; one more fails. Guards a file that grows while it is read.
pub(crate) fn copy_limited(
    reader: &mut dyn Read,
    writer: &mut dyn Write,
    limit: u64,
) -> Result<u64> {
    let copied = std::io::copy(&mut reader.take(limit.saturating_add(1)), writer)?;
    if copied > limit {
        return Err(ExtensionError::TooLarge("larger than 2 GiB".into()));
    }
    Ok(copied)
}

impl ExtensionManager {
    /// Copies a local archive into staging and checks it. Nothing that is installed is read
    /// or changed. The file's name does not matter; the manifest says which platforms fit.
    pub fn fetch_file(&self, archive: &Path) -> Result<Fetched> {
        let meta = fs::symlink_metadata(archive)?;
        if !meta.is_file() {
            return Err(bad("not a regular file"));
        }
        if meta.len() > MAX_ARCHIVE_BYTES {
            return Err(ExtensionError::TooLarge("larger than 2 GiB".into()));
        }
        let staging = Staging::new(self.install_root()?)?;
        let copy = staging.path().join("asset.zip");
        let mut writer = File::create(&copy)?;
        copy_limited(&mut File::open(archive)?, &mut writer, MAX_ARCHIVE_BYTES)?;
        drop(writer);
        let (folder, manifest) = unpack(File::open(&copy)?, &staging, self.os)?;
        Ok(Fetched {
            folder,
            manifest,
            origin: None,
            source: ExtensionSource::File,
            _staging: staging,
        })
    }
}

#[cfg(test)]
#[path = "install_file_tests.rs"]
mod tests;
