//! Receiving ops through a named sync instance, so that the instance is not sent them back.

use serde_json::Value;

use crate::merge_apply::apply_in;
use crate::op_received::{ReceivedOps, append_in};
use crate::{MergeReport, Result, Store};

impl Store {
    /// [`receive_batch`](Store::receive_batch) that also records `remote_id`, the instance the
    /// new ops came through (`None`: not through one), in the same transaction.
    pub fn receive_from(
        &self,
        remote_id: Option<&str>,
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
            Ok((received, apply_in(tx)?))
        })
    }
}

#[cfg(test)]
#[path = "op_origin_tests.rs"]
mod tests;
