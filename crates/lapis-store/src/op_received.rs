//! Ops that arrive from elsewhere are stored, not applied: applying is a later pass.

use lapis_domain::{OpKind, SyncOp};
use rusqlite::Transaction;
use serde_json::Value;

use crate::op_clock::observe_in;
use crate::op_log::insert_op;
use crate::{Result, Store};

/// What [`Store::append_received`] did with a batch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReceivedOps {
    /// The `seq` of each op newly stored.
    pub stored: Vec<i64>,
    /// Ops whose id was already stored.
    pub duplicates: u32,
    /// Index in the batch and why, for each malformed op.
    pub rejected: Vec<(usize, String)>,
    /// A received clock was too far ahead and the local clock was held back.
    pub skewed: bool,
}

impl Store {
    /// Stores received ops in one transaction, unapplied, de-duplicated by `opId`, and moves
    /// the clock past each new one. Ops of a newer schema or an unknown kind are kept like any
    /// other, except that an op of a dataset that is not synced is left out, wherever it came
    /// from: no received row can become an identity, friend or token record. Nothing is
    /// applied to the game tables.
    pub fn append_received(&self, ops: &[Value]) -> Result<ReceivedOps> {
        self.write(|tx| append_in(tx, ops))
    }
}

pub(crate) fn append_in(tx: &Transaction<'_>, ops: &[Value]) -> Result<ReceivedOps> {
    let mut report = ReceivedOps::default();
    for (index, value) in ops.iter().enumerate() {
        let op = match serde_json::from_value::<SyncOp>(value.clone()) {
            Ok(op) => op,
            Err(error) => {
                report.rejected.push((index, error.to_string()));
                continue;
            }
        };
        if let Err(error) = op.check() {
            report.rejected.push((index, error.to_string()));
            continue;
        }
        // Before the clock: a refused op changes nothing here.
        if OpKind::parse(&op.kind).is_some_and(|kind| !kind.dataset().is_synced()) {
            continue;
        }
        match insert_op(tx, &op, true, false)? {
            Some(seq) => {
                report.stored.push(seq);
                report.skewed |= observe_in(tx, op.hlc)?;
            }
            None => report.duplicates += 1,
        }
    }
    Ok(report)
}

#[cfg(test)]
#[path = "op_received_tests.rs"]
mod tests;
