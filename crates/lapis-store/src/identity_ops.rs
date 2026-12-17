//! The identity ops (`protocol/v1/lapis-identity.md`, `lapis-sync.md` §3): the signed kinds
//! (those of the `identity` dataset and `friendToken`, `invite`, `revokedTokens`),
//! `joinRequest` and `joinGrant`. The store keeps and returns them; it never verifies a
//! signature or opens a sealed key. The engine does that when it reads, and skips what does not
//! verify.

use std::collections::BTreeMap;

use lapis_domain::{Dataset, Hlc, OpChange, OpError, OpKind, SyncOp};
use rusqlite::{Rows, Transaction, params_from_iter};
use serde_json::Value;

use crate::merge_apply::Work;
use crate::merge_classify::{Class, classify};
use crate::merge_lww::mark_applied_in;
use crate::merge_report::MergeReport;
use crate::op_log::append_local_in;
use crate::{Result, Store, StoreError};

/// The newest op of one entity of an identity kind.
#[derive(Debug, Clone, PartialEq)]
pub struct IdentityOpRow {
    pub entity: String,
    pub hlc: Hlc,
    pub device_id: String,
    /// `None` for a tombstone.
    pub value: Option<Value>,
    /// Set only on a `userKey` op that came through an instance not carrying `identity`: nothing
    /// signs the record, so the engine does not count it on its word
    /// (`protocol/v1/lapis-identity.md` §5).
    pub unvetted: bool,
}

/// The well formed ops among `rows` of `(op text, unvetted)`, oldest first by `(hlc, deviceId)`.
fn read_ops(mut rows: Rows<'_>) -> Result<Vec<(SyncOp, bool)>> {
    let mut ops = Vec::new();
    while let Some(row) = rows.next()? {
        let op: SyncOp = serde_json::from_str(&row.get::<_, String>(0)?)?;
        if matches!(classify(&op), Class::Apply(_)) {
            ops.push((op, row.get(1)?));
        }
    }
    ops.sort_by(|(a, _), (b, _)| a.order().cmp(&b.order()));
    Ok(ops)
}

fn row_of((op, unvetted): (SyncOp, bool)) -> IdentityOpRow {
    IdentityOpRow {
        entity: op.entity,
        hlc: op.hlc,
        device_id: op.device_id,
        value: op.value,
        unvetted,
    }
}

fn is_identity_kind(kind: OpKind) -> bool {
    kind.is_signed() || matches!(kind.dataset(), Dataset::Identity | Dataset::JoinMailbox)
}

fn refuse(kind: OpKind) -> StoreError {
    StoreError::Op(OpError::Invalid {
        reason: format!("{} is not an identity kind", kind.as_str()),
    })
}

/// One identity op written here, in the caller's transaction.
pub(crate) fn append_identity_in(
    tx: &Transaction<'_>,
    kind: OpKind,
    entity: &str,
    change: &OpChange,
) -> Result<SyncOp> {
    if !is_identity_kind(kind) {
        return Err(refuse(kind));
    }
    // The identity kinds are never removed (`merge_classify`); the mailbox kinds are.
    if kind.is_signed() && matches!(change, OpChange::Tombstone) {
        return Err(StoreError::Op(OpError::Invalid {
            reason: format!("a {} op can't be a tombstone", kind.as_str()),
        }));
    }
    append_local_in(tx, kind, entity, "", change.clone())
}

/// Marks received identity ops applied. Their state is read from the op log, as for `device`.
pub(crate) fn apply_identity(
    tx: &Transaction<'_>,
    work: &[Work],
    report: &mut MergeReport,
) -> Result<()> {
    for item in work.iter().filter(|item| is_identity_kind(item.kind)) {
        mark_applied_in(tx, item.seq)?;
        report.applied += 1;
        match item.kind.dataset() {
            Dataset::JoinMailbox => report.join_mailbox_changed = true,
            Dataset::Friends => report.friend_signed_changed = true,
            _ => report.identity_changed = true,
        }
    }
    Ok(())
}

impl Store {
    /// Appends one identity op written here.
    pub fn write_identity_op(
        &self,
        kind: OpKind,
        entity: &str,
        change: OpChange,
    ) -> Result<SyncOp> {
        let mut ops = self.write_identity_ops(vec![(kind, entity.to_owned(), change)])?;
        ops.pop().ok_or_else(|| refuse(kind))
    }

    /// Appends several identity ops in one transaction: all of them or none.
    pub fn write_identity_ops(&self, ops: Vec<(OpKind, String, OpChange)>) -> Result<Vec<SyncOp>> {
        self.write(|tx| {
            ops.iter()
                .map(|(kind, entity, change)| append_identity_in(tx, *kind, entity, change))
                .collect()
        })
    }

    /// Per entity, the newest op of `kind` by `(hlc, deviceId)`, whether it came from here or
    /// from sync. Ops that are not well formed are left out.
    pub fn identity_ops(&self, kind: OpKind) -> Result<Vec<IdentityOpRow>> {
        if !is_identity_kind(kind) {
            return Err(refuse(kind));
        }
        self.read(|tx| {
            let mut statement = tx.prepare("SELECT op, unvetted FROM sync_ops WHERE kind = ?1")?;
            let mut newest: BTreeMap<String, (SyncOp, bool)> = BTreeMap::new();
            // Oldest first, so the newest of an entity stays.
            for found in read_ops(statement.query([kind.as_str()])?)? {
                newest.insert(found.0.entity.clone(), found);
            }
            Ok(newest.into_values().map(row_of).collect())
        })
    }

    /// Every well formed op of `kind`, all entities, oldest first by `(hlc, deviceId)`.
    pub fn identity_all_versions(&self, kind: OpKind) -> Result<Vec<IdentityOpRow>> {
        if !is_identity_kind(kind) {
            return Err(refuse(kind));
        }
        self.read(|tx| {
            let mut statement = tx.prepare("SELECT op, unvetted FROM sync_ops WHERE kind = ?1")?;
            let ops = read_ops(statement.query([kind.as_str()])?)?;
            Ok(ops.into_iter().map(row_of).collect())
        })
    }

    /// Every op of `kind` for `entity` that is well formed, oldest first by `(hlc, deviceId)`:
    /// several devices may have written a `joinGrant` for one request, and all are read.
    pub fn identity_op_versions(&self, kind: OpKind, entity: &str) -> Result<Vec<IdentityOpRow>> {
        if !is_identity_kind(kind) {
            return Err(refuse(kind));
        }
        self.read(|tx| {
            let mut statement =
                tx.prepare("SELECT op, unvetted FROM sync_ops WHERE kind = ?1 AND entity = ?2")?;
            let ops = read_ops(statement.query([kind.as_str(), entity])?)?;
            Ok(ops.into_iter().map(row_of).collect())
        })
    }

    /// The clock of the newest `identity` dataset op held (a `userKey`, a certificate or a
    /// revocation), or `None` when there is none.
    pub fn newest_identity_hlc(&self) -> Result<Option<Hlc>> {
        let kinds = Dataset::Identity.kinds();
        let marks = vec!["?"; kinds.len()].join(", ");
        self.read(|tx| {
            let newest: Option<String> = tx.query_row(
                &format!("SELECT max(hlc) FROM sync_ops WHERE kind IN ({marks})"),
                params_from_iter(kinds.iter().map(|kind| kind.as_str())),
                |row| row.get(0),
            )?;
            newest
                .map(|text| text.parse::<Hlc>().map_err(StoreError::from))
                .transpose()
        })
    }
}

#[cfg(test)]
#[path = "identity_ops_tests.rs"]
mod tests;
