//! Receiving ops through a named sync instance, so that the instance is not sent them back.

use lapis_domain::{OpKind, SyncOp};
use rusqlite::Transaction;
use serde_json::Value;

use crate::merge_apply::apply_in;
use crate::op_received::{ReceivedOps, append_in};
use crate::{MergeReport, Result, Store};

/// What a receive does with the `unvetted` mark of `userKey` records.
#[derive(Clone, Copy)]
enum Vetting {
    /// Not through an instance: nothing changes.
    Keep,
    Mark,
    Vet,
}

impl Store {
    /// [`receive_from`](Store::receive_from) for a page pulled from instance `remote_id`.
    /// Like every receive it leaves out the datasets that are not synced, so the `userKey`
    /// vetting below has nothing to act on (deferred 0.6.0).
    pub fn receive_pulled(
        &self,
        remote_id: &str,
        ops: &[Value],
    ) -> Result<(ReceivedOps, MergeReport)> {
        self.receive_with(Some(remote_id), Vetting::Vet, ops)
    }

    /// [`receive_batch`](Store::receive_batch) that also records `remote_id`, the instance the
    /// new ops came through (`None`: not through one), in the same transaction. Nothing says
    /// that a named instance carries `identity`, so the new `userKey` records from one are
    /// stored unvetted.
    pub fn receive_from(
        &self,
        remote_id: Option<&str>,
        ops: &[Value],
    ) -> Result<(ReceivedOps, MergeReport)> {
        let vetting = match remote_id {
            Some(_) => Vetting::Mark,
            None => Vetting::Keep,
        };
        self.receive_with(remote_id, vetting, ops)
    }

    fn receive_with(
        &self,
        remote_id: Option<&str>,
        vetting: Vetting,
        ops: &[Value],
    ) -> Result<(ReceivedOps, MergeReport)> {
        self.write(|tx| {
            let received = append_in(tx, ops)?;
            if let Some(remote) = remote_id {
                let mut set = tx.prepare("UPDATE sync_ops SET remote_id = ?1 WHERE seq = ?2")?;
                for seq in &received.stored {
                    set.execute(rusqlite::params![remote, seq])?;
                }
            }
            match vetting {
                Vetting::Keep => {}
                Vetting::Mark => mark_in(tx, &received.stored)?,
                Vetting::Vet => vet_in(tx, ops)?,
            }
            Ok((received, apply_in(tx)?))
        })
    }
}

/// Marks the `userKey` ops among the rows `stored`.
fn mark_in(tx: &Transaction<'_>, stored: &[i64]) -> Result<()> {
    let mut mark = tx.prepare("UPDATE sync_ops SET unvetted = 1 WHERE seq = ?1 AND kind = ?2")?;
    for seq in stored {
        mark.execute(rusqlite::params![seq, OpKind::UserKey.as_str()])?;
    }
    Ok(())
}

/// Clears the mark of every `userKey` op among `ops`, by `opId`: those stored just now never
/// had one, those held from before came again from an instance that carries them.
fn vet_in(tx: &Transaction<'_>, ops: &[Value]) -> Result<()> {
    let mut vet = tx.prepare("UPDATE sync_ops SET unvetted = 0 WHERE op_id = ?1 AND kind = ?2")?;
    let parsed = ops
        .iter()
        .filter_map(|op| serde_json::from_value::<SyncOp>(op.clone()).ok())
        .filter(|op| op.kind == OpKind::UserKey.as_str() && op.check().is_ok());
    for op in parsed {
        vet.execute(rusqlite::params![op.op_id, op.kind])?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "op_origin_tests.rs"]
mod tests;
