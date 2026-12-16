//! Recording save states that came from another device, or that join several: the local
//! lineage row, this device's new head and the node's ops (`protocol/v1/lapis-sync.md` §3.6).

use lapis_domain::{OpChange, OpKind, SaveLineageEntry, SaveNodeValue, save_node_id};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::json;

use crate::merge_lww::op_from;
use crate::merge_report::MergeReport;
use crate::merge_saves::{settle_game_in, valid};
use crate::op_clock::device_in;
use crate::op_log::append_local_in;
use crate::save_ops::{append_if_new, latest_value_in};
use crate::saves::insert_row_in;
use crate::{Result, Store, StoreError};

/// Gives the lineage row `seq` its node and manifest.
fn attach(tx: &Transaction<'_>, seq: i64, node: &str, manifest: &str) -> Result<()> {
    tx.execute(
        "UPDATE save_lineage SET node_id = ?2, manifest = ?3 WHERE seq = ?1",
        params![seq, node, manifest],
    )?;
    Ok(())
}

/// The stored, valid `saveNode` op of `node` for `game`.
fn stored_node(tx: &Transaction<'_>, game: &str, node: &str) -> Result<Option<SaveNodeValue>> {
    let text: Option<String> = tx
        .query_row(
            "SELECT op FROM sync_ops WHERE kind = 'saveNode' AND entity = ?1
             AND json_extract(op, '$.value.gameId') = ?2",
            params![node, game],
            |row| row.get(0),
        )
        .optional()?;
    let Some(text) = text else { return Ok(None) };
    let op = op_from(&text)?;
    match (valid(&op), op.value) {
        (true, Some(value)) => Ok(Some(serde_json::from_value(value)?)),
        _ => Ok(None),
    }
}

/// Moves this device's head to `node` and recomputes the game's save state.
fn finish(tx: &Transaction<'_>, entry: &SaveLineageEntry, node: &str) -> Result<MergeReport> {
    let device = device_in(tx)?;
    let entity = format!("{}/{device}", entry.game_id);
    append_if_new(tx, OpKind::SaveHead, &entity, json!({ "node": node }))?;
    let mut report = MergeReport::default();
    settle_game_in(tx, entry.game_id, &[], &mut report)?;
    Ok(report)
}

fn playtime_in(tx: &Transaction<'_>, game: &str) -> Result<u64> {
    let seconds: Option<i64> = tx
        .query_row(
            "SELECT seconds FROM playtime_totals WHERE game_id = ?1 AND device_id = ?2",
            params![game, device_in(tx)?],
            |row| row.get(0),
        )
        .optional()?;
    Ok(seconds.and_then(|s| u64::try_from(s).ok()).unwrap_or(0))
}

impl Store {
    /// Records that this device's saves now are `node`, a node of another device's history
    /// whose manifest is `manifest`: a lineage row (even when the head's save id is the
    /// same), this device's `saveHead`, and the recomputed save state. No node is created.
    pub fn append_adopted_save(
        &self,
        entry: &SaveLineageEntry,
        manifest: &str,
        node: &str,
    ) -> Result<MergeReport> {
        self.write(|tx| {
            let known = stored_node(tx, &entry.game_id.to_string(), node)?;
            if known.is_none_or(|value| value.manifest != manifest) {
                return Err(StoreError::not_found("save node", node));
            }
            let seq = insert_row_in(tx, entry)?;
            attach(tx, seq, node, manifest)?;
            finish(tx, entry, node)
        })
    }

    /// Records a state that joins `parents` (the heads of a conflict): a new node with those
    /// parents, its lineage row, `labels` as `saveLabel`s of other nodes, this device's head
    /// and the recomputed save state. Returns the node.
    pub fn append_merge_save(
        &self,
        entry: &SaveLineageEntry,
        manifest: &str,
        parents: &[String],
        labels: &[(String, String)],
    ) -> Result<(String, MergeReport)> {
        self.write(|tx| {
            let mut parents = parents.to_vec();
            parents.sort();
            parents.dedup();
            let node = save_node_id(&entry.game_id, manifest, &parents);
            let game = entry.game_id.to_string();
            if latest_value_in(tx, OpKind::SaveNode, &node)?.is_none() {
                let value = SaveNodeValue {
                    game_id: entry.game_id,
                    parents,
                    manifest: manifest.to_owned(),
                    device_id: device_in(tx)?,
                    saved_at: entry.saved_at,
                    size_bytes: entry.size_bytes,
                    playtime_seconds: playtime_in(tx, &game)?,
                    reason: None,
                };
                let change = OpChange::Set(serde_json::to_value(value)?);
                append_local_in(tx, OpKind::SaveNode, &node, "", change)?;
            }
            let seq = insert_row_in(tx, entry)?;
            attach(tx, seq, &node, manifest)?;
            for (target, label) in labels {
                append_if_new(tx, OpKind::SaveLabel, target, json!({ "label": label }))?;
                tx.execute(
                    "UPDATE save_lineage SET label = ?2 WHERE node_id = ?1",
                    params![target, label],
                )?;
            }
            let report = finish(tx, entry, &node)?;
            Ok((node, report))
        })
    }
}

#[cfg(test)]
#[path = "save_merge_tests.rs"]
mod tests;
