//! The `friend` ops and their projection `friend_fields` (`protocol/v1/lapis-identity.md`
//! §16.1): each field of a record is its own entity, and the op with the greatest
//! `(hlc, deviceId)` decides it. The signed friend kinds are kept like the identity ops
//! (`identity_ops.rs`).

use std::collections::{BTreeMap, BTreeSet};

use lapis_domain::{
    FriendField, FriendState, OpChange, OpError, OpKind, UserId, effective_friend_state,
};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::Value;

use crate::identity_ops::append_identity_in;
use crate::merge_apply::Work;
use crate::merge_lww::{candidates_in, mark_applied_in, winner};
use crate::merge_report::MergeReport;
use crate::op_log::append_local_in;
use crate::pending_forgets::cancel_blocks_in;
use crate::{Result, Store, StoreError};

/// The fields of one record that have a value.
pub type FriendFields = BTreeMap<FriendField, Value>;

/// Makes the row of one field agree with its newest op. `true` when the value changed.
fn project_in(tx: &Transaction<'_>, user: &UserId, field: FriendField) -> Result<bool> {
    let candidates = candidates_in(tx, OpKind::Friend, &field.entity(user))?;
    let Some(newest) = winner(&candidates) else {
        return Ok(false);
    };
    let key = params![user.as_str(), field.as_str()];
    let held: Option<String> = tx
        .query_row(
            "SELECT value FROM friend_fields WHERE user_id = ?1 AND field = ?2",
            key,
            |row| row.get(0),
        )
        .optional()?;
    let wanted = newest.value().map(serde_json::to_string).transpose()?;
    match &wanted {
        Some(value) => tx.execute(
            "INSERT OR REPLACE INTO friend_fields (user_id, field, value, hlc)
             VALUES (?1, ?2, ?3, ?4)",
            params![user.as_str(), field.as_str(), value, newest.order.0],
        )?,
        None => tx.execute(
            "DELETE FROM friend_fields WHERE user_id = ?1 AND field = ?2",
            key,
        )?,
    };
    Ok(held != wanted)
}

/// Projects received `friend` ops and marks them applied.
pub(crate) fn apply_friends(
    tx: &Transaction<'_>,
    work: &[Work],
    report: &mut MergeReport,
) -> Result<()> {
    let mut entities = BTreeSet::new();
    for item in work.iter().filter(|item| item.kind == OpKind::Friend) {
        mark_applied_in(tx, item.seq)?;
        report.applied += 1;
        entities.insert(item.op.entity.as_str());
    }
    for (user, field) in entities.into_iter().filter_map(FriendField::parse_entity) {
        if project_in(tx, &user, field)? {
            report.friends_changed.insert(user);
        }
    }
    Ok(())
}

fn record_in(
    tx: &Transaction<'_>,
    user: Option<&UserId>,
) -> Result<BTreeMap<UserId, FriendFields>> {
    let mut statement = tx.prepare(
        "SELECT user_id, field, value FROM friend_fields WHERE ?1 IS NULL OR user_id = ?1",
    )?;
    let rows = statement.query_map([user.map(UserId::as_str)], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut records: BTreeMap<UserId, FriendFields> = BTreeMap::new();
    for row in rows {
        let (user, field, value) = row?;
        let id = UserId::parse(&user)
            .map_err(|_| StoreError::corrupt("friend_fields.user_id", &user))?;
        let field = FriendField::parse(&field)
            .ok_or_else(|| StoreError::corrupt("friend_fields.field", &field))?;
        records
            .entry(id)
            .or_default()
            .insert(field, serde_json::from_str(&value)?);
    }
    Ok(records)
}

fn fields_in(tx: &Transaction<'_>, user: &UserId) -> Result<FriendFields> {
    Ok(record_in(tx, Some(user))?.remove(user).unwrap_or_default())
}

fn append_in(
    tx: &Transaction<'_>,
    user: &UserId,
    field: FriendField,
    change: OpChange,
) -> Result<()> {
    append_local_in(tx, OpKind::Friend, &field.entity(user), "", change)?;
    project_in(tx, user, field)?;
    Ok(())
}

/// Sets (`Some`) or clears (`None`) fields; one that already is so appends nothing.
pub(crate) fn change_in(
    tx: &Transaction<'_>,
    user: &UserId,
    changes: &[(FriendField, Option<Value>)],
) -> Result<()> {
    let held = fields_in(tx, user)?;
    for (field, value) in changes {
        if held.get(field) != value.as_ref() {
            let change = value.clone().map_or(OpChange::Tombstone, OpChange::Set);
            append_in(tx, user, *field, change)?;
        }
    }
    Ok(())
}

/// A tombstone of every field `goes` names, set here or not, so that an older value written
/// elsewhere does not bring the record back. Nothing when none of them is set here.
pub(crate) fn tombstone_in(
    tx: &Transaction<'_>,
    user: &UserId,
    goes: fn(FriendField) -> bool,
) -> Result<()> {
    if fields_in(tx, user)?.keys().any(|field| goes(*field)) {
        for field in FriendField::ALL.into_iter().filter(|field| goes(*field)) {
            append_in(tx, user, field, OpChange::Tombstone)?;
        }
    }
    Ok(())
}

pub(crate) fn check_values(user: &UserId, changes: &[(FriendField, Option<Value>)]) -> Result<()> {
    for (field, value) in changes {
        if let Some(value) = value {
            field.check_for(user, value).map_err(|error| {
                StoreError::Op(OpError::Invalid {
                    reason: error.to_string(),
                })
            })?;
        }
    }
    Ok(())
}

impl Store {
    /// Changes fields of the record of `user`, all or none. A value without the field's shape
    /// is refused.
    pub fn write_friend_fields(
        &self,
        user: &UserId,
        changes: &[(FriendField, Option<Value>)],
    ) -> Result<()> {
        check_values(user, changes)?;
        self.write(|tx| change_in(tx, user, changes))
    }

    /// Compare-and-set for the writes nobody chose here (a `hello`, an accepted invite):
    /// `changes`, and the identity op `with` when given, are written in one transaction only
    /// while the record still stands at `expected`. `false`: nothing was written.
    pub fn write_friend_fields_if(
        &self,
        user: &UserId,
        expected: Option<FriendState>,
        changes: &[(FriendField, Option<Value>)],
        with: Option<(OpKind, String, OpChange)>,
    ) -> Result<bool> {
        check_values(user, changes)?;
        self.write(|tx| {
            if effective_friend_state(&fields_in(tx, user)?) != expected {
                return Ok(false);
            }
            change_in(tx, user, changes)?;
            if let Some((kind, entity, change)) = &with {
                append_identity_in(tx, *kind, entity, change)?;
            }
            Ok(true)
        })
    }

    /// The fields of `user`'s record; empty when there is none.
    pub fn friend_fields(&self, user: &UserId) -> Result<FriendFields> {
        self.read(|tx| fields_in(tx, user))
    }

    /// Every user with at least one field.
    pub fn friend_records(&self) -> Result<BTreeMap<UserId, FriendFields>> {
        self.read(|tx| record_in(tx, None))
    }

    /// Removes the record of `user`; nothing happens when there is none. The fields
    /// [`FriendField::kept_by_removal`] names stay.
    pub fn remove_friend_record(&self, user: &UserId) -> Result<()> {
        self.write(|tx| tombstone_in(tx, user, |field| !field.kept_by_removal()))
    }

    /// Removes every field of `user`'s record, the block with it, and what a block still
    /// had to be forgotten: only the local user unblocks.
    pub fn unblock_friend(&self, user: &UserId) -> Result<()> {
        self.write(|tx| {
            cancel_blocks_in(tx, user)?;
            tombstone_in(tx, user, |_| true)
        })
    }

    /// Moves the record of `old` to `new`, leaving out the fields in `drop`, and removes the
    /// old one, in one transaction. Whatever `new` had is replaced, except a block: a blocked
    /// `new` stays blocked and takes neither token. `false` when `old` has no record that
    /// stands, or is `new`.
    pub fn rekey_friend(&self, old: &UserId, new: &UserId, drop: &[FriendField]) -> Result<bool> {
        if old == new {
            return Ok(false);
        }
        self.write(|tx| {
            let held = fields_in(tx, old)?;
            // What a removal or an earlier move left behind is not a record.
            if effective_friend_state(&held).is_none() {
                return Ok(false);
            }
            let blocked =
                effective_friend_state(&fields_in(tx, new)?) == Some(FriendState::Blocked);
            let stays = |field| {
                blocked
                    && matches!(
                        field,
                        FriendField::Blocked
                            | FriendField::TokenForThem
                            | FriendField::TokenFromThem
                    )
            };
            let changes: Vec<_> = FriendField::ALL
                .into_iter()
                .filter(|field| !stays(*field))
                .map(|field| {
                    let kept = held.get(&field).filter(|_| !drop.contains(&field));
                    (field, kept.cloned())
                })
                .collect();
            change_in(tx, new, &changes)?;
            tombstone_in(tx, old, |_| true)?;
            Ok(true)
        })
    }
}

#[cfg(test)]
#[path = "friends_ops_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "friends_block_tests.rs"]
mod block_tests;
