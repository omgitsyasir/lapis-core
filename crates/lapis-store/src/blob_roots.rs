//! What the blob store must keep (`protocol/v1/lapis-sync.md` §4, garbage collection), as far
//! as the database knows it.

use std::collections::BTreeSet;

use lapis_domain::{OpKind, is_blob_hex};

use crate::media_rows::local_media_in;
use crate::save_ops::{latest_by_entity_in, latest_value_in};
use crate::{Result, Store};

/// The blobs the database refers to.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct BlobRoots {
    /// Manifests and everything else named directly. The files a manifest lists are not
    /// here: reading the manifest is the caller's.
    pub blobs: BTreeSet<String>,
    /// The manifests among `blobs`.
    pub manifests: BTreeSet<String>,
}

impl BlobRoots {
    fn manifest(&mut self, hex: &str) {
        if is_blob_hex(hex) {
            self.manifests.insert(hex.to_owned());
            self.blobs.insert(hex.to_owned());
        }
    }
}

impl Store {
    /// The manifest of every entry of the local save history (nothing is pruned yet), the
    /// manifest of each device's newest `saveHead` node, and every file of each live
    /// `configProfile`, and the blob of every `Local` media override.
    pub fn blob_roots(&self) -> Result<BlobRoots> {
        self.read(|tx| {
            let mut roots = BlobRoots::default();
            let manifests: Vec<String> = tx
                .prepare("SELECT DISTINCT manifest FROM save_lineage WHERE manifest IS NOT NULL")?
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            for manifest in &manifests {
                roots.manifest(manifest);
            }
            for head in latest_by_entity_in(tx, OpKind::SaveHead)?
                .into_values()
                .flatten()
            {
                let Some(node) = head["node"].as_str() else {
                    continue;
                };
                if let Some(Some(value)) = latest_value_in(tx, OpKind::SaveNode, node)?
                    && let Some(manifest) = value["manifest"].as_str()
                {
                    roots.manifest(manifest);
                }
            }
            // P4-core-06: blobs that ops above a remote's `pushed_seq` refer to join the roots
            // here once that column exists. No remote exists yet, so none are waiting.
            for profile in latest_by_entity_in(tx, OpKind::ConfigProfile)?
                .into_values()
                .flatten()
            {
                let files = profile["files"].as_array().into_iter().flatten();
                for blob in files.filter_map(|f| f["blob"].as_str()) {
                    if is_blob_hex(blob) {
                        roots.blobs.insert(blob.to_owned());
                    }
                }
            }
            // User media: the blob of a copy is the name of its file.
            for (_, path, _) in local_media_in(tx)? {
                let name = path.rsplit('/').next().unwrap_or_default();
                if let Some((blob, _)) = name.split_once('.')
                    && is_blob_hex(blob)
                {
                    roots.blobs.insert(blob.to_owned());
                }
            }
            Ok(roots)
        })
    }
}

#[cfg(test)]
#[path = "blob_roots_tests.rs"]
mod tests;
