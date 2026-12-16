//! The op log: `sync_ops` rows, appended by local writes and by `append_received`, and read
//! back in `seq` order for the passes that build on it.

use lapis_domain::{MAX_BATCH_OPS, OpChange, OpKind, SyncOp};
use rusqlite::{Transaction, params};

use crate::op_clock::tick_in;
use crate::{Result, Store, StoreError};

/// A stored op and what this engine did with it.
#[derive(Debug, Clone, PartialEq)]
pub struct LoggedOp {
    /// Local; orders pushes.
    pub seq: i64,
    pub op: SyncOp,
    pub from_remote: bool,
    pub applied: bool,
}

/// Stores `op`; `None` when an op with its id is already there.
pub(crate) fn insert_op(
    tx: &Transaction<'_>,
    op: &SyncOp,
    from_remote: bool,
    applied: bool,
) -> Result<Option<i64>> {
    let added = tx.execute(
        "INSERT OR IGNORE INTO sync_ops
             (op_id, hlc, device_id, kind, entity, field, schema, op, from_remote, applied)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            op.op_id,
            op.hlc.to_string(),
            op.device_id,
            op.kind,
            op.entity,
            op.field,
            op.schema,
            serde_json::to_string(op)?,
            from_remote,
            applied,
        ],
    )?;
    Ok((added > 0).then(|| tx.last_insert_rowid()))
}

/// Appends an op written here, in the caller's transaction. An op over the size limit fails
/// the whole write.
pub(crate) fn append_local_in(
    tx: &Transaction<'_>,
    kind: OpKind,
    entity: &str,
    field: &str,
    change: OpChange,
) -> Result<SyncOp> {
    let (hlc, device) = tick_in(tx)?;
    let op = SyncOp::local(&device, hlc, kind, entity, field, change);
    op.check()?;
    insert_op(tx, &op, false, true)?;
    Ok(op)
}

impl Store {
    /// Up to `limit` ops (at most [`MAX_BATCH_OPS`]) with `seq` above `after_seq`, oldest first.
    pub fn ops_since(&self, after_seq: i64, limit: u32) -> Result<Vec<LoggedOp>> {
        let limit = usize::try_from(limit)
            .unwrap_or(usize::MAX)
            .min(MAX_BATCH_OPS);
        self.read(|tx| {
            tx.prepare(
                "SELECT seq, op, from_remote, applied FROM sync_ops
                 WHERE seq > ?1 ORDER BY seq LIMIT ?2",
            )?
            .query_and_then(params![after_seq, limit as i64], |row| {
                let text: String = row.get("op")?;
                Ok::<_, StoreError>(LoggedOp {
                    seq: row.get("seq")?,
                    op: serde_json::from_str(&text)?,
                    from_remote: row.get("from_remote")?,
                    applied: row.get("applied")?,
                })
            })?
            .collect()
        })
    }

    /// The `seq` of the newest op; 0 when there are none.
    pub fn newest_op_seq(&self) -> Result<i64> {
        self.read(|tx| {
            Ok(
                tx.query_row("SELECT coalesce(max(seq), 0) FROM sync_ops", [], |row| {
                    row.get(0)
                })?,
            )
        })
    }
}

#[cfg(test)]
#[path = "op_log_tests.rs"]
mod tests;
