//! The peers the friend transport of this device has still to forget
//! (`protocol/v1/lapis-identity.md` §16.5): written with the removal or block that decides it,
//! deleted when the transport has answered or the local user takes the decision back. One row
//! per transport and user; never synced.

use lapis_domain::{FriendField, TransportId, UserId};
use rusqlite::{Transaction, params};
use serde_json::Value;

use crate::friends_ops::{change_in, check_values, tombstone_in};
use crate::{Result, Store, StoreError};

/// Why a peer is forgotten: the `cause` of `friend.forgetPeer`. Ordered: a later one in this
/// list replaces an earlier one for the same transport and user, never the other way round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ForgetCause {
    /// A plain `remove_friend`, or that removal landing by sync: the only one the sidecar
    /// may put off, to deliver what is queued.
    Remove,
    /// Their `friendRemove`: no cause is named, which the sidecar takes as a block.
    Theirs,
    /// A block: at once.
    Block,
}

impl ForgetCause {
    /// The `cause` named to the sidecar.
    pub fn wire(self) -> Option<&'static str> {
        match self {
            Self::Remove => Some("remove"),
            Self::Block => Some("block"),
            Self::Theirs => None,
        }
    }

    fn stored(self) -> &'static str {
        self.wire().unwrap_or("theirs")
    }

    fn parse(text: &str) -> Result<Self> {
        match text {
            "remove" => Ok(Self::Remove),
            "theirs" => Ok(Self::Theirs),
            "block" => Ok(Self::Block),
            _ => Err(StoreError::corrupt("pending_forgets.cause", text)),
        }
    }
}

/// One peer to be forgotten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingForget {
    pub transport: TransportId,
    /// The user the removal or block was about.
    pub user_id: UserId,
    pub cause: ForgetCause,
    /// Pairing gave this transport, so another record's claim does not keep the peer.
    pub paired: bool,
    /// The deferral that ends once the user's calls are answered and none was put off.
    pub lifts_ms: Option<i64>,
    pub at_ms: i64,
}

/// A [`PendingForget`] as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingForgetRow {
    /// New whenever the row is written, so that an answer deletes only what it answered.
    pub seq: i64,
    pub forget: PendingForget,
}

fn rows_in(tx: &Transaction<'_>) -> Result<Vec<PendingForgetRow>> {
    let mut statement = tx.prepare(
        "SELECT seq, transport_kind, transport_id, user_id, cause, paired, lifts_ms, at_ms
         FROM pending_forgets ORDER BY seq",
    )?;
    let rows = statement.query_map([], |row| {
        let transport = TransportId {
            kind: row.get(1)?,
            id: row.get(2)?,
        };
        let user: String = row.get(3)?;
        let cause: String = row.get(4)?;
        Ok((
            row.get(0)?,
            transport,
            user,
            cause,
            row.get(5)?,
            row.get(6)?,
            row.get(7)?,
        ))
    })?;
    rows.map(|row| {
        let (seq, transport, user, cause, paired, lifts_ms, at_ms) = row?;
        let user_id = UserId::parse(&user)
            .map_err(|_| StoreError::corrupt("pending_forgets.user_id", &user))?;
        let forget = PendingForget {
            transport,
            user_id,
            cause: ForgetCause::parse(&cause)?,
            paired,
            lifts_ms,
            at_ms,
        };
        Ok(PendingForgetRow { seq, forget })
    })
    .collect()
}

/// Writes one row, keeping the stronger cause of the one it replaces.
fn put_in(tx: &Transaction<'_>, forget: &PendingForget) -> Result<()> {
    let held = rows_in(tx)?.into_iter().map(|row| row.forget);
    let held = held
        .filter(|h| h.transport == forget.transport && h.user_id == forget.user_id)
        .collect::<Vec<_>>();
    let cause = held.iter().map(|h| h.cause).fold(forget.cause, Ord::max);
    let paired = forget.paired || held.iter().any(|h| h.paired);
    tx.execute(
        "INSERT OR REPLACE INTO pending_forgets
             (transport_kind, transport_id, user_id, cause, paired, lifts_ms, at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            forget.transport.kind,
            forget.transport.id,
            forget.user_id.as_str(),
            cause.stored(),
            paired,
            forget.lifts_ms,
            forget.at_ms
        ],
    )?;
    Ok(())
}

pub(crate) fn cancel_blocks_in(tx: &Transaction<'_>, user: &UserId) -> Result<()> {
    tx.execute(
        "DELETE FROM pending_forgets WHERE user_id = ?1 AND cause = 'block'",
        [user.as_str()],
    )?;
    Ok(())
}

impl Store {
    /// Every peer still to be forgotten, oldest first.
    pub fn pending_forgets(&self) -> Result<Vec<PendingForgetRow>> {
        self.read(rows_in)
    }

    /// Adds peers to be forgotten, all or none.
    pub fn put_pending_forgets(&self, forgets: &[PendingForget]) -> Result<()> {
        self.write(|tx| forgets.iter().try_for_each(|forget| put_in(tx, forget)))
    }

    /// [`Store::remove_friend_record`] and the peers it leaves to be forgotten, in one
    /// transaction.
    pub fn remove_friend_record_forgetting(
        &self,
        user: &UserId,
        forgets: &[PendingForget],
    ) -> Result<()> {
        self.write(|tx| {
            forgets.iter().try_for_each(|forget| put_in(tx, forget))?;
            tombstone_in(tx, user, |field| !field.kept_by_removal())
        })
    }

    /// Writes the fields of a block, makes every forget still waiting for `user` a block's
    /// and adds `forgets`, in one transaction.
    pub fn block_friend(
        &self,
        user: &UserId,
        changes: &[(FriendField, Option<Value>)],
        forgets: &[PendingForget],
    ) -> Result<()> {
        check_values(user, changes)?;
        self.write(|tx| {
            change_in(tx, user, changes)?;
            for row in rows_in(tx)? {
                let mut forget = row.forget;
                if forget.user_id == *user {
                    forget.cause = ForgetCause::Block;
                    forget.lifts_ms = None;
                    put_in(tx, &forget)?;
                }
            }
            forgets.iter().try_for_each(|forget| put_in(tx, forget))
        })
    }

    /// Deletes the rows a transport has answered; one written again since then stays.
    pub fn forgets_answered(&self, seqs: &[i64]) -> Result<()> {
        self.write(|tx| {
            for seq in seqs {
                tx.execute("DELETE FROM pending_forgets WHERE seq = ?1", [seq])?;
            }
            Ok(())
        })
    }

    /// A call of `user` was put off: no later answer ends their deferral.
    pub fn keep_deferral(&self, user: &UserId) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "UPDATE pending_forgets SET lifts_ms = NULL WHERE user_id = ?1",
                [user.as_str()],
            )?;
            Ok(())
        })
    }

    /// The local user paired with `transport` again: drops every forget of it that a block
    /// did not ask for.
    pub fn cancel_pending_removes(&self, transport: &TransportId) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "DELETE FROM pending_forgets
                 WHERE transport_kind = ?1 AND transport_id = ?2 AND cause <> 'block'",
                params![transport.kind, transport.id],
            )?;
            Ok(())
        })
    }
}

#[cfg(test)]
#[path = "pending_forgets_tests.rs"]
mod tests;
