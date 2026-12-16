//! Where snapshots are kept: their manifests under the game's folder, their files in the blob
//! store.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lapis_domain::{ManifestFile, SnapshotManifest, is_blob_hex};
use lapis_fs::{BlobStore, hash_file, write_atomic};
use uuid::Uuid;

use crate::error::{at, bad_json};
use crate::snapshot::{PREFIX, Snapshot, is_plain_relative};
use crate::{Captured, Result, SavesError};

/// `{store_dir}/{game_id}/snapshots/{hex}.json` for the fingerprints, and the files in the
/// blob store `{data_dir}/blobs`, where `store_dir` is `{data_dir}/save-snapshots`.
#[derive(Debug, Clone)]
pub struct SnapshotStore {
    dir: PathBuf,
    pub(crate) blobs: BlobStore,
}

impl SnapshotStore {
    pub fn new(store_dir: &Path, game_id: Uuid) -> Self {
        let data_dir = store_dir.parent().unwrap_or(store_dir);
        Self::with_blobs(store_dir, BlobStore::in_data_dir(data_dir), game_id)
    }

    pub fn with_blobs(store_dir: &Path, blobs: BlobStore, game_id: Uuid) -> Self {
        Self {
            dir: store_dir.join(game_id.to_string()),
            blobs,
        }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where the file with this hash is, or would be, in the blob store.
    pub(crate) fn blob(&self, blake3: &str) -> Result<PathBuf> {
        Ok(self.blobs.path(blake3)?)
    }

    pub(crate) fn manifest(&self, hex: &str) -> PathBuf {
        self.dir.join("snapshots").join(format!("{hex}.json"))
    }

    /// Stores the captured files and returns their fingerprint; `None` when there are none.
    pub fn save(&self, captured: &Captured) -> Result<Option<String>> {
        let snapshot = &captured.snapshot;
        if snapshot.files.is_empty() {
            return Ok(None);
        }
        for (file, source) in snapshot.files.iter().zip(&captured.sources) {
            if self.blobs.keep(&file.blake3)? {
                continue;
            }
            if self.blobs.put_file(source)?.0 != file.blake3 {
                return Err(SavesError::SaveChanged(source.clone()));
            }
        }
        let fingerprint = snapshot.fingerprint();
        let path = self.manifest(fingerprint.trim_start_matches(PREFIX));
        let json = serde_json::to_vec_pretty(snapshot).map_err(bad_json(&path))?;
        write_atomic(&path, &json)?;
        Ok(Some(fingerprint))
    }

    /// Stores the snapshot's manifest as a blob (`protocol/v1/lapis-sync.md` §3.6) and
    /// returns its name.
    pub fn put_manifest(&self, snapshot: &Snapshot) -> Result<String> {
        let files = snapshot
            .files
            .iter()
            .map(|f| ManifestFile {
                rule: f.rule.clone(),
                path: f.relative.clone(),
                size: f.size,
                blake3: f.blake3.clone(),
                category: f.category,
            })
            .collect();
        let bytes = SnapshotManifest { files }.to_canonical_bytes();
        Ok(self.blobs.put_bytes(&bytes)?.0)
    }

    /// The snapshot with this fingerprint, checked to be what it says.
    pub fn load(&self, save_id: &str) -> Result<Snapshot> {
        let hex = save_id
            .strip_prefix(PREFIX)
            .filter(|h| is_blob_hex(h))
            .ok_or_else(|| SavesError::MissingSnapshot(save_id.to_owned()))?;
        let path = self.manifest(hex);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(SavesError::MissingSnapshot(save_id.to_owned()));
            }
            Err(e) => return Err(at(&path)(e)),
        };
        let snapshot: Snapshot = serde_json::from_slice(&bytes).map_err(bad_json(&path))?;
        let safe = snapshot
            .files
            .iter()
            .all(|f| is_blob_hex(&f.blake3) && is_plain_relative(&f.relative));
        if !safe || snapshot.fingerprint() != save_id {
            return Err(SavesError::CorruptSnapshot(save_id.to_owned()));
        }
        Ok(snapshot)
    }

    /// Where to read the file with this hash from, when it is there and intact: the blob
    /// store, or else a copy an earlier build left in `<game>/blobs/`, which is moved into
    /// the store on the way (and read in place when that fails).
    pub(crate) fn locate(&self, blake3: &str) -> Result<Option<PathBuf>> {
        if self.blobs.verify(blake3)? {
            return Ok(Some(self.blobs.path(blake3)?));
        }
        let legacy = self.dir.join("blobs").join(blake3);
        if !legacy.is_file() {
            return Ok(None);
        }
        match self.blobs.adopt(&legacy, blake3) {
            Ok(true) => Ok(Some(self.blobs.path(blake3)?)),
            Ok(false) => Ok(None),
            Err(_) => Ok((hash_file(&legacy)?.1 == blake3).then_some(legacy)),
        }
    }
}
