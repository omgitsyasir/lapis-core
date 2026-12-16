//! The save history of a game as the op log holds it: every device's nodes, labels and heads
//! (`protocol/v1/lapis-sync.md` §3.6), read for listing and for resolving conflicts.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use lapis_domain::{OpKind, SaveNodeValue};
use rusqlite::{OptionalExtension, Transaction, params};
use uuid::Uuid;

use crate::merge_lww::op_from;
use crate::merge_saves::{graph_in, valid};
use crate::save_ops::latest_value_in;
use crate::{Result, Store};

/// One node of a game's save history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveNodeRow {
    pub node: String,
    pub game_id: Uuid,
    pub parents: Vec<String>,
    /// The blob holding the node's manifest.
    pub manifest: String,
    pub device_id: String,
    pub saved_at: DateTime<Utc>,
    /// The newest `saveLabel`, else the label of a local entry of the node.
    pub label: Option<String>,
    pub reason: Option<String>,
    pub size_bytes: u64,
    pub playtime_seconds: Option<u64>,
    /// The node was merged with another state of different content, or was set aside as a
    /// conflict copy here.
    pub conflict: bool,
    /// The devices whose current head is this node.
    pub head_of: Vec<String>,
}

fn nodes_in(tx: &Transaction<'_>, game: Uuid) -> Result<Vec<(String, SaveNodeValue)>> {
    let mut statement = tx.prepare(
        "SELECT op FROM sync_ops
         WHERE kind = 'saveNode' AND json_extract(op, '$.value.gameId') = ?1",
    )?;
    let rows = statement.query_map([game.to_string()], |row| row.get::<_, String>(0))?;
    let mut found: BTreeMap<String, SaveNodeValue> = BTreeMap::new();
    for text in rows {
        let op = op_from(&text?)?;
        if !valid(&op) {
            continue;
        }
        let Some(value) = &op.value else { continue };
        found.insert(op.entity, serde_json::from_value(value.clone())?);
    }
    Ok(found.into_iter().collect())
}

/// How many nodes the longest chain of parents leading to each node has.
fn depths(rows: &[SaveNodeRow]) -> BTreeMap<&str, usize> {
    let parents: BTreeMap<&str, &[String]> = rows
        .iter()
        .map(|row| (row.node.as_str(), row.parents.as_slice()))
        .collect();
    let mut depths: BTreeMap<&str, usize> = BTreeMap::new();
    for row in rows {
        // Walked up with a stack: the graph is acyclic, but a bad history must not loop.
        let mut stack = vec![(row.node.as_str(), false)];
        let mut steps = 0usize;
        while let Some((node, expanded)) = stack.pop() {
            steps += 1;
            if steps > 4 * rows.len() * rows.len().max(1) || depths.contains_key(node) {
                continue;
            }
            let above = parents.get(node).copied().unwrap_or_default();
            if expanded {
                let deepest = above
                    .iter()
                    .filter_map(|p| depths.get(p.as_str()))
                    .max()
                    .map_or(0, |d| d + 1);
                depths.insert(node, deepest);
            } else {
                stack.push((node, true));
                stack.extend(above.iter().map(|p| (p.as_str(), false)));
            }
        }
    }
    depths
}

pub(crate) fn rows_in(tx: &Transaction<'_>, game: Uuid) -> Result<Vec<SaveNodeRow>> {
    let nodes = nodes_in(tx, game)?;
    let (heads, _) = graph_in(tx, game)?;
    let manifests: BTreeMap<&str, &str> = nodes
        .iter()
        .map(|(id, value)| (id.as_str(), value.manifest.as_str()))
        .collect();
    let mut merged_over: Vec<&str> = Vec::new();
    for (_, value) in &nodes {
        if value.parents.len() < 2 {
            continue;
        }
        for parent in &value.parents {
            if manifests
                .get(parent.as_str())
                .is_some_and(|m| *m != value.manifest)
            {
                merged_over.push(parent);
            }
        }
    }

    let mut rows = Vec::with_capacity(nodes.len());
    for (id, value) in &nodes {
        let local_label: Option<String> = tx
            .query_row(
                "SELECT label FROM save_lineage WHERE game_id = ?1 AND node_id = ?2
                 AND label IS NOT NULL ORDER BY recorded_at DESC, seq DESC LIMIT 1",
                params![game.to_string(), id],
                |row| row.get(0),
            )
            .optional()?;
        let label = match latest_value_in(tx, OpKind::SaveLabel, id)? {
            Some(Some(set)) => set.get("label").and_then(|l| l.as_str()).map(str::to_owned),
            _ => local_label,
        };
        let set_aside: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM save_lineage WHERE game_id = ?1 AND node_id = ?2
                 AND conflict = 1)",
            params![game.to_string(), id],
            |row| row.get(0),
        )?;
        rows.push(SaveNodeRow {
            node: id.clone(),
            game_id: game,
            parents: value.parents.clone(),
            manifest: value.manifest.clone(),
            device_id: value.device_id.clone(),
            saved_at: value.saved_at,
            label,
            reason: value.reason.clone(),
            size_bytes: value.size_bytes.unwrap_or(0),
            playtime_seconds: Some(value.playtime_seconds),
            conflict: set_aside || merged_over.contains(&id.as_str()),
            head_of: heads
                .iter()
                .filter(|(_, node)| *node == id)
                .map(|(device, _)| device.clone())
                .collect(),
        });
    }
    // A child is newer than its parents even when the clock gave them one time.
    let depths: BTreeMap<String, usize> = depths(&rows)
        .into_iter()
        .map(|(node, depth)| (node.to_owned(), depth))
        .collect();
    let depth = |row: &SaveNodeRow| depths.get(&row.node).copied().unwrap_or(0);
    rows.sort_by(|a, b| (b.saved_at, depth(b), &b.node).cmp(&(a.saved_at, depth(a), &a.node)));
    Ok(rows)
}

impl Store {
    /// Every node of `game`'s history from any device, newest first (a tie in time puts a child before its
    /// parents, then the greater node id first).
    pub fn save_nodes(&self, game: Uuid) -> Result<Vec<SaveNodeRow>> {
        self.read(|tx| rows_in(tx, game))
    }

    /// One node of `game`'s history.
    pub fn save_node(&self, game: Uuid, node: &str) -> Result<Option<SaveNodeRow>> {
        Ok(self
            .save_nodes(game)?
            .into_iter()
            .find(|row| row.node == node))
    }
}

#[cfg(test)]
#[path = "save_graph_tests.rs"]
mod tests;
