//! Key rotations that friends announced and the user has not accepted yet (Since
//! 0.1.0-beta.11, `protocol/v1/lapis-identity.md` §13). They survive restarts and are never
//! synced. The envelope is stored as verified by the engine; the store checks nothing.

use lapis_domain::UserId;
use rusqlite::{OptionalExtension, Transaction, params};

use crate::document_cache::{PutOutcome, peer_exists};
use crate::{Result, Store, StoreError};

/// A rotation of a known user to a new key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRotation {
    pub old_user_id: UserId,
    pub new_user_id: UserId,
    pub new_public_key: [u8; 32],
    pub at_ms: i64,
    /// The HLC text of the `keyRotation` document; the greater string is the newer statement.
    pub version: String,
    pub seen_at_ms: i64,
    /// The verified `keyRotation` envelope as JSON text.
    pub envelope: String,
}

type Raw = (String, String, Vec<u8>, i64, String, i64, String);

const SELECT: &str = "SELECT old_user_id, new_user_id, new_public_key, at_ms, version, \
                      seen_at_ms, envelope FROM pending_rotations";

fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Raw> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
    ))
}

fn build(raw: Raw) -> Result<PendingRotation> {
    let (old, new, key, at_ms, version, seen_at_ms, envelope) = raw;
    let user =
        |column, text: &str| UserId::parse(text).map_err(|_| StoreError::corrupt(column, text));
    Ok(PendingRotation {
        old_user_id: user("pending_rotations.old_user_id", &old)?,
        new_user_id: user("pending_rotations.new_user_id", &new)?,
        new_public_key: <[u8; 32]>::try_from(key)
            .map_err(|k| StoreError::corrupt("pending_rotations.new_public_key", k.len()))?,
        at_ms,
        version,
        seen_at_ms,
        envelope,
    })
}

fn pending_in(tx: &Transaction<'_>, old: &UserId) -> Result<Option<PendingRotation>> {
    let raw = tx
        .query_row(
            &format!("{SELECT} WHERE old_user_id = ?1"),
            [old.as_str()],
            read,
        )
        .optional()?;
    raw.map(build).transpose()
}

impl Store {
    /// Keeps `rotation` for a known user. The newest version wins per old user: an equal or
    /// older one is `Stale`. `NotFound` for an unknown user.
    pub fn put_pending_rotation(&self, rotation: &PendingRotation) -> Result<PutOutcome> {
        self.write(|tx| {
            if !peer_exists(tx, &rotation.old_user_id)? {
                return Err(StoreError::not_found("peer", &rotation.old_user_id));
            }
            if let Some(held) = pending_in(tx, &rotation.old_user_id)?
                && held.version >= rotation.version
            {
                return Ok(PutOutcome::Stale);
            }
            tx.execute(
                "INSERT OR REPLACE INTO pending_rotations \
                 (old_user_id, new_user_id, new_public_key, at_ms, version, seen_at_ms, envelope) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    rotation.old_user_id.as_str(),
                    rotation.new_user_id.as_str(),
                    rotation.new_public_key.as_slice(),
                    rotation.at_ms,
                    rotation.version,
                    rotation.seen_at_ms,
                    rotation.envelope
                ],
            )?;
            Ok(PutOutcome::Stored)
        })
    }

    /// The rotation `old` announced, if any.
    pub fn pending_rotation(&self, old: &UserId) -> Result<Option<PendingRotation>> {
        self.read(|tx| pending_in(tx, old))
    }

    /// Every pending rotation, by old UserID.
    pub fn pending_rotations(&self) -> Result<Vec<PendingRotation>> {
        self.read(|tx| {
            let mut statement = tx.prepare(&format!("{SELECT} ORDER BY old_user_id"))?;
            let rows = statement.query_map([], read)?;
            rows.map(|raw| build(raw?)).collect()
        })
    }

    /// Forgets the rotation `old` announced; true when there was one.
    pub fn remove_pending_rotation(&self, old: &UserId) -> Result<bool> {
        self.write(|tx| {
            let gone = tx.execute(
                "DELETE FROM pending_rotations WHERE old_user_id = ?1",
                [old.as_str()],
            )?;
            Ok(gone > 0)
        })
    }
}

#[cfg(test)]
#[path = "document_rotations_tests.rs"]
mod tests;
