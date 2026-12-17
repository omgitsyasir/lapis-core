//! The avatars the database knows (`protocol/v1/lapis-identity.md` §11; Since 0.1.0-beta.11):
//! one row per friend naming the hash of the avatar held in the blob store, and the avatar
//! hashes the user's own `profile` ops name. The bytes live in the blob store; nothing here
//! is verified (the engine checks the hash and the image header before it stores a row).

use std::collections::BTreeSet;

use lapis_domain::{OpKind, UserId, is_blob_hex, op_blob_refs};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::Value;

use crate::document_cache::peer_exists;
use crate::merge_classify::{Class, classify};
use crate::{Result, Store, StoreError};

/// A friend's avatar row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerAvatar {
    /// BLAKE3 of the bytes, the blob's name.
    pub hash: String,
    pub received_at_ms: i64,
}

/// The avatar hashes of every well formed `profile` op, whichever version verifies: the store
/// cannot verify a signature, so a leaked old avatar stays until the op log is pruned.
pub(crate) fn own_avatar_hashes_in(tx: &Transaction<'_>) -> Result<BTreeSet<String>> {
    let mut statement = tx.prepare("SELECT op FROM sync_ops WHERE kind = ?1")?;
    let texts = statement.query_map([OpKind::Profile.as_str()], |row| row.get::<_, String>(0))?;
    let mut hashes = BTreeSet::new();
    for text in texts {
        let op: lapis_domain::SyncOp = serde_json::from_str(&text?)?;
        if !matches!(classify(&op), Class::Apply(_)) {
            continue;
        }
        let value: Value = serde_json::to_value(&op)?;
        hashes.extend(op_blob_refs(&value).blobs);
    }
    Ok(hashes)
}

pub(crate) fn friend_avatar_hashes_in(tx: &Transaction<'_>) -> Result<BTreeSet<String>> {
    let mut statement = tx.prepare("SELECT hash FROM friend_avatars")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    Ok(rows
        .collect::<rusqlite::Result<BTreeSet<String>>>()?
        .into_iter()
        .filter(|hash| is_blob_hex(hash))
        .collect())
}

impl Store {
    /// Records that the avatar `hash` is held for a known peer, replacing the peer's previous
    /// row. `NotFound` for an unknown peer; `InvalidBlob` for a hash that is not a blob name.
    pub fn set_peer_avatar(&self, user_id: &UserId, hash: &str, now_ms: i64) -> Result<()> {
        if !is_blob_hex(hash) {
            return Err(StoreError::InvalidBlob(hash.to_owned()));
        }
        self.write(|tx| {
            if !peer_exists(tx, user_id)? {
                return Err(StoreError::not_found("peer", user_id));
            }
            tx.execute(
                "INSERT OR REPLACE INTO friend_avatars (user_id, hash, received_at_ms) \
                 VALUES (?1, ?2, ?3)",
                params![user_id.as_str(), hash, now_ms],
            )?;
            Ok(())
        })
    }

    /// The avatar held for a peer, if any.
    pub fn peer_avatar(&self, user_id: &UserId) -> Result<Option<PeerAvatar>> {
        self.read(|tx| {
            Ok(tx
                .query_row(
                    "SELECT hash, received_at_ms FROM friend_avatars WHERE user_id = ?1",
                    [user_id.as_str()],
                    |row| {
                        Ok(PeerAvatar {
                            hash: row.get(0)?,
                            received_at_ms: row.get(1)?,
                        })
                    },
                )
                .optional()?)
        })
    }

    /// Removes a peer's avatar row (the blob stays until collected).
    pub fn clear_peer_avatar(&self, user_id: &UserId) -> Result<bool> {
        self.write(|tx| {
            let gone = tx.execute(
                "DELETE FROM friend_avatars WHERE user_id = ?1",
                [user_id.as_str()],
            )?;
            Ok(gone > 0)
        })
    }

    /// The hashes of every friend's avatar.
    pub fn friend_avatar_hashes(&self) -> Result<BTreeSet<String>> {
        self.read(friend_avatar_hashes_in)
    }

    /// The avatar hashes the user's own `profile` ops name, every well formed one.
    pub fn own_avatar_hashes(&self) -> Result<BTreeSet<String>> {
        self.read(own_avatar_hashes_in)
    }

    /// Whether `hash` is an avatar core knows: a friend's row or named by an own profile op.
    /// The engine serves no other blob.
    pub fn avatar_known(&self, hash: &str) -> Result<bool> {
        if !is_blob_hex(hash) {
            return Ok(false);
        }
        self.read(|tx| {
            let friend: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM friend_avatars WHERE hash = ?1 LIMIT 1",
                    [hash],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(friend.is_some() || own_avatar_hashes_in(tx)?.contains(hash))
        })
    }
}

#[cfg(test)]
#[path = "document_avatars_tests.rs"]
mod tests;
