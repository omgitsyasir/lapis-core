//! Snapshots that arrive as blobs (`protocol/v1/lapis-sync.md` §3.6, §4): another device's
//! manifest and the files it lists, in the blob store, are made loadable like a local save.

use std::collections::BTreeSet;

use lapis_domain::{SnapshotManifest, is_blob_hex};
use lapis_fs::write_atomic;

use crate::error::bad_json;
use crate::snapshot::{PREFIX, Snapshot, SnapshotFile, is_plain_relative};
use crate::{Result, SavesError, SnapshotStore};

impl SnapshotStore {
    /// The blobs of the snapshot whose manifest is `manifest` that are not stored here: the
    /// manifest itself when it is absent, else every file it lists that is absent.
    pub fn missing_blobs(&self, manifest: &str) -> Result<Vec<String>> {
        if !self.blobs.contains(manifest) {
            return Ok(vec![manifest.to_owned()]);
        }
        let listed = self.read_manifest(manifest)?;
        let missing: BTreeSet<String> = listed
            .files
            .into_iter()
            .map(|file| file.blake3)
            .filter(|blake3| !self.blobs.contains(blake3))
            .collect();
        Ok(missing.into_iter().collect())
    }

    /// Makes the snapshot of `manifest` loadable and returns its save id (its fingerprint).
    /// Every file must be stored already, and the names must be safe. Importing again changes
    /// nothing.
    pub fn import_manifest(&self, manifest: &str) -> Result<String> {
        if !self.blobs.contains(manifest) {
            return Err(SavesError::MissingBlob(manifest.to_owned()));
        }
        let listed = self.read_manifest(manifest)?;
        let mut files = Vec::with_capacity(listed.files.len());
        for file in listed.files {
            if !self.blobs.contains(&file.blake3) {
                return Err(SavesError::MissingBlob(file.blake3));
            }
            files.push(SnapshotFile {
                rule: file.rule,
                relative: file.path,
                size: file.size,
                blake3: file.blake3,
                category: file.category,
            });
        }
        files.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
        let snapshot = Snapshot { files };
        let fingerprint = snapshot.fingerprint();
        let path = self.manifest(fingerprint.trim_start_matches(PREFIX));
        let json = serde_json::to_vec_pretty(&snapshot).map_err(bad_json(&path))?;
        write_atomic(&path, &json)?;
        Ok(fingerprint)
    }

    /// The manifest blob, checked against its name and for names that could do harm.
    fn read_manifest(&self, manifest: &str) -> Result<SnapshotManifest> {
        let damaged = || SavesError::CorruptSnapshot(manifest.to_owned());
        if !is_blob_hex(manifest) {
            return Err(damaged());
        }
        let bytes = self.blobs.read_verified(manifest)?;
        let parsed: SnapshotManifest = serde_json::from_slice(&bytes).map_err(|_| damaged())?;
        let safe = parsed
            .files
            .iter()
            .all(|f| is_blob_hex(&f.blake3) && is_plain_relative(&f.path));
        if safe { Ok(parsed) } else { Err(damaged()) }
    }
}

#[cfg(test)]
#[path = "snapshot_import_tests.rs"]
mod tests;
