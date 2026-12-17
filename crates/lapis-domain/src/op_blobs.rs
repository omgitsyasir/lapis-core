//! The blobs an op refers to (`protocol/v1/lapis-sync.md` §4), read from its JSON.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::{OpKind, is_blob_hex};

/// What an op's value names, as BLAKE3 hex. Junk (a hash that is not 64 lowercase hex digits,
/// a value of the wrong shape) names nothing.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OpBlobRefs {
    /// Snapshot manifests (a `saveNode`'s). The files a manifest lists are not here: they are
    /// only known by reading the manifest.
    pub manifests: BTreeSet<String>,
    /// Every other blob: a config profile's files and the media of a game.
    pub blobs: BTreeSet<String>,
}

impl OpBlobRefs {
    /// Whether the op refers to no blob.
    pub fn is_empty(&self) -> bool {
        self.manifests.is_empty() && self.blobs.is_empty()
    }
}

/// The blobs referred to by `op`, an op as JSON (`kind` and `value` are read).
///
/// - `saveNode`: `value.manifest`.
/// - `configProfile`: the `blob` of every file of the value.
/// - `game`: every `{"blob": hex, "sizeBytes": n}` object anywhere in the value (media).
/// - `profile`: the `avatar.hash` of the signed envelope in `value` (read from its payload,
///   unverified: it is only a reference, the blob is checked by hash when it arrives).
/// - any other kind: none.
pub fn op_blob_refs(op: &Value) -> OpBlobRefs {
    let mut found = OpBlobRefs::default();
    let (Some(kind), Some(value)) = (
        op.get("kind")
            .and_then(Value::as_str)
            .and_then(OpKind::parse),
        op.get("value"),
    ) else {
        return found;
    };
    match kind {
        OpKind::SaveNode => {
            if let Some(manifest) = value.get("manifest").and_then(Value::as_str)
                && is_blob_hex(manifest)
            {
                found.manifests.insert(manifest.to_owned());
            }
        }
        OpKind::ConfigProfile => {
            let files = value.get("files").and_then(Value::as_array);
            for file in files.into_iter().flatten() {
                if let Some(blob) = file.get("blob").and_then(Value::as_str)
                    && is_blob_hex(blob)
                {
                    found.blobs.insert(blob.to_owned());
                }
            }
        }
        OpKind::Game => scan_media(value, &mut found.blobs),
        OpKind::Profile => {
            if let Some(hash) = profile_avatar(value) {
                found.blobs.insert(hash);
            }
        }
        _ => {}
    }
    found
}

/// The avatar hash a `profile` op's envelope names, if its payload is well formed JSON.
fn profile_avatar(value: &Value) -> Option<String> {
    let payload = value.get("payload")?.as_str()?;
    let bytes = crate::base64url_decode(payload).ok()?;
    let document: Value = serde_json::from_slice(&bytes).ok()?;
    let hash = document.get("avatar")?.get("hash")?.as_str()?;
    is_blob_hex(hash).then(|| hash.to_owned())
}

fn scan_media(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            if let Some(blob) = map.get("blob").and_then(Value::as_str)
                && is_blob_hex(blob)
                && map.get("sizeBytes").is_some_and(Value::is_u64)
            {
                found.insert(blob.to_owned());
            }
            map.values().for_each(|inner| scan_media(inner, found));
        }
        Value::Array(items) => items.iter().for_each(|item| scan_media(item, found)),
        _ => {}
    }
}

#[cfg(test)]
#[path = "op_blobs_tests.rs"]
mod tests;
