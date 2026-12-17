//! What the blob store must keep (`protocol/v1/lapis-sync.md` §4, garbage collection), as far
//! as the database knows it.

use std::collections::BTreeSet;

use lapis_domain::{OpKind, is_blob_hex, op_blob_refs};
use serde_json::Value;

use crate::document_avatars::{friend_avatar_hashes_in, own_avatar_hashes_in};
use crate::media_rows::local_media_in;
use crate::remote_state::pending_rows;
use crate::remotes::remotes_in;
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
    /// `configProfile`, the blob of every `Local` media override, the avatar hash of every own
    /// `profile` op and every friend's avatar.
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
            // Avatars: those of every own profile op, and of every friend.
            roots.blobs.extend(own_avatar_hashes_in(tx)?);
            roots.blobs.extend(friend_avatar_hashes_in(tx)?);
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

impl Store {
    /// What the ops not yet pushed to some instance refer to: for each instance, the ops
    /// [`pending_for_remote`](Store::pending_for_remote) would send (above its `pushed_seq`,
    /// of its datasets and unknown kinds, not received through it), read for their blobs.
    /// Manifests are in both sets, like in [`blob_roots`](Store::blob_roots). Empty when
    /// there is no instance.
    pub fn unpushed_blob_roots(&self) -> Result<BlobRoots> {
        self.read(|tx| {
            let mut roots = BlobRoots::default();
            for remote in remotes_in(tx)? {
                for (_, text, _, _) in
                    pending_rows(tx, &remote.remote_id, &remote.datasets, i64::MAX)?
                {
                    let op: Value = serde_json::from_str(&text)?;
                    let refs = op_blob_refs(&op);
                    for manifest in &refs.manifests {
                        roots.manifest(manifest);
                    }
                    roots.blobs.extend(refs.blobs);
                }
            }
            Ok(roots)
        })
    }
}

#[cfg(test)]
#[path = "blob_roots_tests.rs"]
mod tests;
