//! The identity ops (`protocol/v1/lapis-identity.md`, `lapis-sync.md` §3): `userKey`,
//! `deviceCertificate`, `deviceRevocation`, `joinRequest` and `joinGrant`. The store keeps and
//! returns them; it never verifies a signature or opens a sealed key. The engine does that when
//! it reads, and skips what does not verify.

use std::collections::BTreeMap;

use lapis_domain::{Dataset, Hlc, OpChange, OpError, OpKind, SyncOp};
use rusqlite::{Transaction, params_from_iter};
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
}

fn is_identity_kind(kind: OpKind) -> bool {
    matches!(kind.dataset(), Dataset::Identity | Dataset::JoinMailbox)
}

fn refuse(kind: OpKind) -> StoreError {
    StoreError::Op(OpError::Invalid {
        reason: format!("{} is not an identity kind", kind.as_str()),
    })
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
        if let Some((kind, _, _)) = ops.iter().find(|(kind, _, _)| !is_identity_kind(*kind)) {
            return Err(refuse(*kind));
        }
        // The identity kinds are never removed (`merge_classify`); the mailbox kinds are.
        let removes = |kind: OpKind, change: &OpChange| {
            kind.is_signed() && matches!(change, OpChange::Tombstone)
        };
        if let Some((kind, _, _)) = ops.iter().find(|(kind, _, change)| removes(*kind, change)) {
            return Err(StoreError::Op(OpError::Invalid {
                reason: format!("a {} op can't be a tombstone", kind.as_str()),
            }));
        }
        self.write(|tx| {
            ops.iter()
                .map(|(kind, entity, change)| {
                    append_local_in(tx, *kind, entity, "", change.clone())
                })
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
            let mut statement = tx.prepare("SELECT op FROM sync_ops WHERE kind = ?1")?;
            let texts = statement.query_map([kind.as_str()], |row| row.get::<_, String>(0))?;
            let mut newest: BTreeMap<String, SyncOp> = BTreeMap::new();
            for text in texts {
                let op: SyncOp = serde_json::from_str(&text?)?;
                if !matches!(classify(&op), Class::Apply(_)) {
                    continue;
                }
                let wins = newest
                    .get(&op.entity)
                    .is_none_or(|held| op.order() > held.order());
                if wins {
                    newest.insert(op.entity.clone(), op);
                }
            }
            Ok(newest
                .into_values()
                .map(|op| IdentityOpRow {
                    entity: op.entity,
                    hlc: op.hlc,
                    device_id: op.device_id,
                    value: op.value,
                })
                .collect())
        })
    }

    /// Every well formed op of `kind`, all entities, oldest first by `(hlc, deviceId)`.
    pub fn identity_all_versions(&self, kind: OpKind) -> Result<Vec<IdentityOpRow>> {
        if !is_identity_kind(kind) {
            return Err(refuse(kind));
        }
        self.read(|tx| {
            let mut statement = tx.prepare("SELECT op FROM sync_ops WHERE kind = ?1")?;
            let texts = statement.query_map([kind.as_str()], |row| row.get::<_, String>(0))?;
            let mut ops = Vec::new();
            for text in texts {
                let op: SyncOp = serde_json::from_str(&text?)?;
                if matches!(classify(&op), Class::Apply(_)) {
                    ops.push(op);
                }
            }
            ops.sort_by(|a, b| a.order().cmp(&b.order()));
            Ok(ops
                .into_iter()
                .map(|op| IdentityOpRow {
                    entity: op.entity,
                    hlc: op.hlc,
                    device_id: op.device_id,
                    value: op.value,
                })
                .collect())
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
                tx.prepare("SELECT op FROM sync_ops WHERE kind = ?1 AND entity = ?2")?;
            let texts =
                statement.query_map([kind.as_str(), entity], |row| row.get::<_, String>(0))?;
            let mut ops = Vec::new();
            for text in texts {
                let op: SyncOp = serde_json::from_str(&text?)?;
                if matches!(classify(&op), Class::Apply(_)) {
                    ops.push(op);
                }
            }
            ops.sort_by(|a, b| a.order().cmp(&b.order()));
            Ok(ops
                .into_iter()
                .map(|op| IdentityOpRow {
                    entity: op.entity,
                    hlc: op.hlc,
                    device_id: op.device_id,
                    value: op.value,
                })
                .collect())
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
