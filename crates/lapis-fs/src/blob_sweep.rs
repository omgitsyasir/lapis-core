//! Sweeping the blob store: deletes what no root names and nobody touched for a while.

use std::collections::BTreeSet;
use std::fs;
use std::time::{Duration, SystemTime};

use crate::Result;
use crate::blob::{BlobStore, is_blob_hex};
use crate::error::at;

/// How long an unreferenced blob is kept: a blob written a moment ago may not be named by
/// anything yet.
pub const BLOB_GC_MIN_AGE: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SweepReport {
    /// Blobs left: named by a root, or too young.
    pub kept: u64,
    pub deleted: u64,
    pub deleted_bytes: u64,
    /// Blobs that could not be deleted.
    pub failed: u64,
}

impl BlobStore {
    /// Deletes every blob that is not in `roots` and was last written (or reused) `min_age`
    /// or more before `now`. Only `<2 hex>/<64 hex>` files are looked at, `.incoming/` and
    /// anything else never; links are not followed.
    pub fn sweep(
        &self,
        roots: &BTreeSet<String>,
        min_age: Duration,
        now: SystemTime,
    ) -> Result<SweepReport> {
        let mut report = SweepReport::default();
        let entries = match fs::read_dir(self.root()) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(report),
            Err(e) => return Err(at(self.root())(e)),
        };
        for shard in entries {
            let shard = shard.map_err(at(self.root()))?;
            let name = shard.file_name().to_string_lossy().into_owned();
            let is_shard =
                name.len() == 2 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
            if !is_shard || !shard.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let folder = shard.path();
            for blob in fs::read_dir(&folder).map_err(at(&folder))? {
                let blob = blob.map_err(at(&folder))?;
                let file = blob.file_name().to_string_lossy().into_owned();
                let plain = blob.file_type().is_ok_and(|t| t.is_file());
                if !plain || !is_blob_hex(&file) || !file.starts_with(&name) {
                    continue;
                }
                let metadata = blob.metadata().ok();
                let old_enough = metadata
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .is_some_and(|modified| modified + min_age <= now);
                if roots.contains(&file) || !old_enough {
                    report.kept += 1;
                } else if fs::remove_file(blob.path()).is_ok() {
                    report.deleted += 1;
                    report.deleted_bytes += metadata.map_or(0, |m| m.len());
                } else {
                    report.failed += 1;
                }
            }
            // Fails while blobs are left, which is fine.
            let _ = fs::remove_dir(&folder);
        }
        Ok(report)
    }
}

#[cfg(test)]
#[path = "blob_sweep_tests.rs"]
mod tests;
