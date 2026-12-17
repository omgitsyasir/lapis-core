//! The cache of friends' documents (`protocol/v1/lapis-identity.md` §9; Since 0.1.0-beta.11):
//! the users whose documents are accepted (`document_peers`) and the newest accepted document
//! of each kind per user (`friend_documents`). None of it is synced or written to the op log.
//!
//! The store verifies nothing cryptographic: every function takes data the engine has already
//! verified, and keeps it as given.

use lapis_domain::UserId;
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::Value;

use lapis_domain::OpError;

use crate::document_rows::{SELECT, document_in, is_hint, merged, read_row};
use crate::{Result, Store, StoreError};

/// A user whose documents are accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerRow {
    pub user_id: UserId,
    pub public_key: [u8; 32],
    pub added_at_ms: i64,
}

/// One cached document.
#[derive(Debug, Clone, PartialEq)]
pub struct DocRow {
    /// `profile`, `presence`, `stats` or `revokedTokens`.
    pub kind: String,
    /// The HLC text; the greater string is the newer document.
    pub version: String,
    pub issued_at_ms: i64,
    pub received_at_ms: i64,
    /// Whether it came through a relay rather than from the user's own device.
    pub via_relay: bool,
    /// The sanitized document: the only thing the API reads.
    pub doc: Value,
    /// The verified original, the only thing a relay hands over; `None` after a re-key.
    pub envelope: Option<String>,
}

/// What [`Store::put_document`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PutOutcome {
    Stored,
    /// An equal or older version: nothing changed.
    Stale,
}

pub(crate) fn invalid(reason: &str) -> StoreError {
    StoreError::Op(OpError::Invalid {
        reason: reason.to_owned(),
    })
}

fn key_of(bytes: Vec<u8>) -> Result<[u8; 32]> {
    <[u8; 32]>::try_from(bytes)
        .map_err(|b| StoreError::corrupt("document_peers.public_key", b.len()))
}

pub(crate) fn peer_exists(tx: &Transaction<'_>, user: &UserId) -> Result<bool> {
    let found: Option<i64> = tx
        .query_row(
            "SELECT 1 FROM document_peers WHERE user_id = ?1",
            [user.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

impl Store {
    /// Accepts documents of `user_id`, verified with `public_key`. Idempotent; a different key
    /// for a known user is refused (a UserID is the hash of its key, so it cannot happen).
    pub fn put_peer(&self, user_id: &UserId, public_key: &[u8; 32], now_ms: i64) -> Result<()> {
        self.write(|tx| {
            let held: Option<Vec<u8>> = tx
                .query_row(
                    "SELECT public_key FROM document_peers WHERE user_id = ?1",
                    [user_id.as_str()],
                    |row| row.get(0),
                )
                .optional()?;
            match held {
                Some(key) if key != public_key => Err(invalid("a peer has another key")),
                Some(_) => Ok(()),
                None => {
                    tx.execute(
                        "INSERT INTO document_peers (user_id, public_key, added_at_ms) \
                         VALUES (?1, ?2, ?3)",
                        params![user_id.as_str(), public_key.as_slice(), now_ms],
                    )?;
                    Ok(())
                }
            }
        })
    }

    /// The key the documents of `user_id` verify against; `None` for an unknown user.
    pub fn peer_key(&self, user_id: &UserId) -> Result<Option<[u8; 32]>> {
        let key: Option<Vec<u8>> = self.read(|tx| {
            Ok(tx
                .query_row(
                    "SELECT public_key FROM document_peers WHERE user_id = ?1",
                    [user_id.as_str()],
                    |row| row.get(0),
                )
                .optional()?)
        })?;
        key.map(key_of).transpose()
    }

    /// Every peer, by UserID.
    pub fn peers(&self) -> Result<Vec<PeerRow>> {
        let rows: Vec<(String, Vec<u8>, i64)> = self.read(|tx| {
            let mut statement = tx.prepare(
                "SELECT user_id, public_key, added_at_ms FROM document_peers ORDER BY user_id",
            )?;
            let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })?;
        rows.into_iter()
            .map(|(user, key, added_at_ms)| {
                let user_id = UserId::parse(&user)
                    .map_err(|_| StoreError::corrupt("document_peers.user_id", &user))?;
                Ok(PeerRow {
                    user_id,
                    public_key: key_of(key)?,
                    added_at_ms,
                })
            })
            .collect()
    }

    /// Forgets `user_id`: the peer, its documents, its avatar row and a pending rotation, in
    /// one transaction. True when the user was known. The avatar blob stays until collected.
    pub fn remove_peer(&self, user_id: &UserId) -> Result<bool> {
        self.write(|tx| {
            let id = user_id.as_str();
            for table in ["friend_documents", "friend_avatars", "pending_rotations"] {
                let column = if table == "pending_rotations" {
                    "old_user_id"
                } else {
                    "user_id"
                };
                tx.execute(&format!("DELETE FROM {table} WHERE {column} = ?1"), [id])?;
            }
            let gone = tx.execute("DELETE FROM document_peers WHERE user_id = ?1", [id])?;
            Ok(gone > 0)
        })
    }

    /// Stores `row` for a known peer when it is newer than the cached one of its kind; an
    /// equal or older version is `Stale` and changes nothing. A last-seen hint (`doc.hint`
    /// true) only raises `lastSeenMs`: a direct presence is otherwise left as it is, and a
    /// direct presence always replaces a hint.
    pub fn put_document(&self, user_id: &UserId, row: &DocRow) -> Result<PutOutcome> {
        let kind_ok =
            ["profile", "presence", "stats", "revokedTokens"].contains(&row.kind.as_str());
        if !kind_ok || (is_hint(&row.doc) && row.kind != "presence") {
            return Err(invalid("not a cached kind"));
        }
        self.write(|tx| {
            if !peer_exists(tx, user_id)? {
                return Err(StoreError::not_found("peer", user_id));
            }
            let row = match document_in(tx, user_id, &row.kind)? {
                None => row.clone(),
                Some(held) => match merged(&held, row) {
                    Some(kept) => kept,
                    None => return Ok(PutOutcome::Stale),
                },
            };
            tx.execute(
                "INSERT OR REPLACE INTO friend_documents \
                 (user_id, kind, version, issued_at_ms, received_at_ms, via_relay, doc, envelope) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    user_id.as_str(),
                    row.kind,
                    row.version,
                    row.issued_at_ms,
                    row.received_at_ms,
                    row.via_relay,
                    serde_json::to_string(&row.doc)?,
                    row.envelope
                ],
            )?;
            Ok(PutOutcome::Stored)
        })
    }

    /// The cached document of `kind`, if any.
    pub fn document(&self, user_id: &UserId, kind: &str) -> Result<Option<DocRow>> {
        self.read(|tx| document_in(tx, user_id, kind))
    }

    /// Every cached document of `user_id`, by kind.
    pub fn documents_of(&self, user_id: &UserId) -> Result<Vec<DocRow>> {
        self.read(|tx| {
            let mut statement =
                tx.prepare(&format!("{SELECT} WHERE user_id = ?1 ORDER BY kind"))?;
            let rows = statement.query_map([user_id.as_str()], read_row)?;
            rows.map(|row| row?.into_doc()).collect()
        })
    }

    /// Gives the peer `old` the UserID `new` and the key `new_key`, in one transaction: its
    /// documents move with `envelope` cleared (so they can never be relayed, and the first
    /// document signed by the new key replaces them), its avatar row moves, and its pending
    /// rotation is deleted. `NotFound` when `old` is unknown; refused when `new` is known.
    pub fn rekey_peer(&self, old: &UserId, new: &UserId, new_key: &[u8; 32]) -> Result<()> {
        self.write(|tx| {
            if !peer_exists(tx, old)? {
                return Err(StoreError::not_found("peer", old));
            }
            if old == new || peer_exists(tx, new)? {
                return Err(invalid("the new UserID is known already"));
            }
            let (o, n) = (old.as_str(), new.as_str());
            tx.execute(
                "UPDATE document_peers SET user_id = ?2, public_key = ?3 WHERE user_id = ?1",
                params![o, n, new_key.as_slice()],
            )?;
            tx.execute(
                "UPDATE friend_documents SET user_id = ?2, envelope = NULL WHERE user_id = ?1",
                params![o, n],
            )?;
            tx.execute(
                "UPDATE friend_avatars SET user_id = ?2 WHERE user_id = ?1",
                params![o, n],
            )?;
            tx.execute("DELETE FROM pending_rotations WHERE old_user_id = ?1", [o])?;
            Ok(())
        })
    }
}

#[cfg(test)]
#[path = "document_cache_tests.rs"]
mod tests;
