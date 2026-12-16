//! Local saves and their nodes in the content-addressed history
//! (`protocol/v1/lapis-sync.md` §3.6).

use lapis_domain::SaveLineageEntry;
use rusqlite::params;

use crate::op_clock::device_in;
use crate::save_ops::node_in;
use crate::saves::{insert_save_in, read_entry};
use crate::{Result, Store};

impl Store {
    /// [`append_save`](Store::append_save) for a state whose files are stored: the entry, its
    /// node and the ops that node adds (`saveNode`, `saveHead`, `saveLabel`) in one
    /// transaction. `manifest` is the blob holding its manifest. Only this device's own local
    /// saves get a node. Returns whether the entry was added.
    pub fn append_local_save(&self, entry: &SaveLineageEntry, manifest: &str) -> Result<bool> {
        self.write(|tx| {
            let Some(seq) = insert_save_in(tx, entry)? else {
                return Ok(false);
            };
            node_in(tx, seq, manifest)?;
            Ok(true)
        })
    }

    /// This device's local save entries that have no node yet, oldest first, with their `seq`.
    pub fn saves_without_node(&self) -> Result<Vec<(i64, SaveLineageEntry)>> {
        self.read(|tx| {
            let device = device_in(tx)?;
            tx.prepare(
                "SELECT * FROM save_lineage
                 WHERE provider = 'local' AND device_id = ?1 AND node_id IS NULL
                 ORDER BY recorded_at, seq",
            )?
            .query_and_then(params![device], |row| {
                Ok((row.get::<_, i64>("seq")?, read_entry(row)?))
            })?
            .collect()
        })
    }

    /// Gives an older entry its node, from the blob holding its manifest. The node's parents
    /// come from the entries it descends from that have nodes, so parents go first. `None`
    /// when the entry is not this device's own local save; an entry that has a node keeps it.
    pub fn attach_save_node(&self, seq: i64, manifest: &str) -> Result<Option<String>> {
        self.write(|tx| node_in(tx, seq, manifest))
    }
}

#[cfg(test)]
#[path = "save_nodes_tests.rs"]
mod tests;
