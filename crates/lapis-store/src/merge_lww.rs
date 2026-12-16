//! Winners among ops (`protocol/v1/lapis-sync.md` §2.2, §3): the op with the greatest
//! `(hlc, deviceId)` wins. Candidates are every op of an entity that this build can apply,
//! whether or not it was applied yet, so a winner never depends on what arrived when.

use lapis_domain::{OpChange, OpKind, SyncOp};
use rusqlite::{Transaction, params};

use crate::merge_classify::{Class, classify};
use crate::{Result, StoreError};

/// The order of an op: its clock text, then its device.
pub(crate) type Order = (String, String);

#[derive(Debug, Clone)]
pub(crate) struct Candidate {
    pub order: Order,
    pub field: String,
    pub change: OpChange,
}

impl Candidate {
    pub(crate) fn of(op: &SyncOp) -> Self {
        let change = match (&op.value, op.tombstone) {
            (Some(value), _) => OpChange::Set(value.clone()),
            _ => OpChange::Tombstone,
        };
        Self {
            order: (op.hlc.to_string(), op.device_id.clone()),
            field: op.field.clone(),
            change,
        }
    }

    pub(crate) fn value(&self) -> Option<&serde_json::Value> {
        match &self.change {
            OpChange::Set(value) => Some(value),
            OpChange::Tombstone => None,
        }
    }
}

/// Every op of `kind` on `entity` that can be applied, in no particular order.
pub(crate) fn candidates_in(
    tx: &Transaction<'_>,
    kind: OpKind,
    entity: &str,
) -> Result<Vec<Candidate>> {
    let mut statement = tx.prepare("SELECT op FROM sync_ops WHERE kind = ?1 AND entity = ?2")?;
    let rows = statement.query_map(params![kind.as_str(), entity], |row| {
        row.get::<_, String>(0)
    })?;
    let mut found = Vec::new();
    for text in rows {
        let op: SyncOp = serde_json::from_str(&text?)?;
        if matches!(classify(&op), Class::Apply(_)) {
            found.push(Candidate::of(&op));
        }
    }
    Ok(found)
}

/// The greatest candidate.
pub(crate) fn winner<'a>(
    candidates: impl IntoIterator<Item = &'a Candidate>,
) -> Option<&'a Candidate> {
    candidates.into_iter().max_by(|a, b| a.order.cmp(&b.order))
}

pub(crate) fn mark_applied_in(tx: &Transaction<'_>, seq: i64) -> Result<()> {
    tx.execute("UPDATE sync_ops SET applied = 1 WHERE seq = ?1", [seq])?;
    Ok(())
}

/// Sets back to unapplied the ops that depend on the game's record, so that a later create
/// applies them again.
pub(crate) fn unapply_dependents_in(tx: &Transaction<'_>, game_id: &str) -> Result<()> {
    tx.execute(
        "UPDATE sync_ops SET applied = 0 WHERE applied = 1 AND (
             (kind IN ('playtime', 'achievement', 'saveHead') AND entity LIKE ?1 || '/%')
          OR (kind = 'achievementDefinitions' AND entity = ?1))",
        [game_id],
    )?;
    for kind in ["session", "configProfile"] {
        tx.execute(
            "UPDATE sync_ops SET applied = 0
             WHERE applied = 1 AND kind = ?1 AND json_extract(op, '$.value.gameId') = ?2",
            params![kind, game_id],
        )?;
    }
    Ok(())
}

/// A stored op row as the op.
pub(crate) fn op_from(text: &str) -> Result<SyncOp, StoreError> {
    Ok(serde_json::from_str(text)?)
}
