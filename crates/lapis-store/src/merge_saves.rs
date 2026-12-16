//! Applying received save history (`protocol/v1/lapis-sync.md` §3.6). Nodes live in the op log
//! and need no game. Labels are written onto local lineage rows. Heads are reduced over the
//! node graph per game: divergence is recorded as a conflict and never resolved here, and a
//! history that only moved on is reported as a fast-forward candidate for the caller to follow.

use std::collections::{BTreeMap, BTreeSet};

use lapis_domain::{HeadsOutcome, Hlc, NodeInfo, OpKind, SaveNodeValue, SyncOp, reduce_heads};
use rusqlite::{Transaction, params};
use uuid::Uuid;

use crate::Result;
use crate::codec::{time_to_text, uuid_from_text};
use crate::merge_apply::Work;
use crate::merge_classify::{Class, classify, game_of};
use crate::merge_game::is_stored;
use crate::merge_lww::{candidates_in, mark_applied_in, op_from, winner};
use crate::merge_report::{FastForward, MergeReport};
use crate::op_clock::device_in;

/// Saves the received nodes, labels and heads of `work`.
pub(crate) fn apply_saves(
    tx: &Transaction<'_>,
    work: &[Work],
    report: &mut MergeReport,
) -> Result<()> {
    let mut touched: BTreeSet<Uuid> = BTreeSet::new();
    let mut heads: BTreeMap<Uuid, Vec<i64>> = BTreeMap::new();
    let mut labels: BTreeMap<&str, Vec<i64>> = BTreeMap::new();
    for item in work {
        match item.kind {
            OpKind::SaveNode => {
                mark_applied_in(tx, item.seq)?;
                report.applied += 1;
                touched.extend(game_of(&item.op));
            }
            OpKind::SaveLabel => labels
                .entry(item.op.entity.as_str())
                .or_default()
                .push(item.seq),
            OpKind::SaveHead => {
                if let Some(game) = game_of(&item.op) {
                    heads.entry(game).or_default().push(item.seq);
                    touched.insert(game);
                }
            }
            _ => {}
        }
    }
    for (node, seqs) in labels {
        apply_label(tx, node, report)?;
        for seq in &seqs {
            mark_applied_in(tx, *seq)?;
        }
        report.applied += u32::try_from(seqs.len()).unwrap_or(u32::MAX);
    }
    for game in touched {
        let pending = heads.remove(&game).unwrap_or_default();
        settle_game_in(tx, game, &pending, report)?;
    }
    Ok(())
}

/// The newest `saveLabel` of `node` onto the local lineage rows that carry the node.
fn apply_label(tx: &Transaction<'_>, node: &str, report: &mut MergeReport) -> Result<()> {
    let candidates = candidates_in(tx, OpKind::SaveLabel, node)?;
    let Some(value) = winner(&candidates).and_then(|c| c.value()) else {
        return Ok(());
    };
    let label = value.get("label").and_then(|label| label.as_str());
    let mut statement = tx.prepare(
        "SELECT DISTINCT game_id FROM save_lineage WHERE node_id = ?1 AND label IS NOT ?2",
    )?;
    let games: Vec<String> = statement
        .query_map(params![node, label], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    tx.execute(
        "UPDATE save_lineage SET label = ?2 WHERE node_id = ?1 AND label IS NOT ?2",
        params![node, label],
    )?;
    for game in games {
        report
            .changed_games
            .insert(uuid_from_text("save_lineage.game_id", &game)?);
    }
    Ok(())
}

/// The newest head of each device for `game`, and every node of its history, from the op log.
pub(crate) fn graph_in(
    tx: &Transaction<'_>,
    game: Uuid,
) -> Result<(BTreeMap<String, String>, BTreeMap<String, NodeInfo>)> {
    let key = game.to_string();
    let mut best: BTreeMap<String, (Hlc, String)> = BTreeMap::new();
    let mut statement =
        tx.prepare("SELECT op FROM sync_ops WHERE kind = 'saveHead' AND entity LIKE ?1 || '/%'")?;
    let rows = statement.query_map([&key], |row| row.get::<_, String>(0))?;
    for text in rows {
        let op = op_from(&text?)?;
        let Some(node) = valid(&op).then(|| head_node(&op)).flatten() else {
            continue;
        };
        let newer = best.get(&op.device_id).is_none_or(|(hlc, _)| op.hlc > *hlc);
        if newer {
            best.insert(op.device_id.clone(), (op.hlc, node));
        }
    }
    let heads = best
        .into_iter()
        .map(|(device, (_, node))| (device, node))
        .collect();

    let mut nodes = BTreeMap::new();
    let mut statement = tx.prepare(
        "SELECT op FROM sync_ops
         WHERE kind = 'saveNode' AND json_extract(op, '$.value.gameId') = ?1",
    )?;
    let rows = statement.query_map([&key], |row| row.get::<_, String>(0))?;
    for text in rows {
        let op = op_from(&text?)?;
        if !valid(&op) {
            continue;
        }
        let Some(value) = &op.value else { continue };
        let value: SaveNodeValue = serde_json::from_value(value.clone())?;
        nodes.insert(
            op.entity.clone(),
            NodeInfo {
                parents: value.parents,
                order: (op.hlc, op.device_id.clone()),
            },
        );
    }
    Ok((heads, nodes))
}

pub(crate) fn valid(op: &SyncOp) -> bool {
    matches!(classify(op), Class::Apply(_))
}

fn head_node(op: &SyncOp) -> Option<String> {
    Some(op.value.as_ref()?.get("node")?.as_str()?.to_owned())
}

/// What the heads of `game` add up to now.
pub(crate) fn outcome_in(tx: &Transaction<'_>, game: Uuid) -> Result<HeadsOutcome> {
    let (heads, nodes) = graph_in(tx, game)?;
    Ok(reduce_heads(&game, &heads, &nodes))
}

/// Recomputes the save state of one game. `pending` are its unapplied head ops: applied when
/// the graph is complete, left for a later pass when it is not or the record is missing.
pub(crate) fn settle_game_in(
    tx: &Transaction<'_>,
    game: Uuid,
    pending: &[i64],
    report: &mut MergeReport,
) -> Result<()> {
    let key = game.to_string();
    if !is_stored(tx, &key)? {
        report.deferred += u32::try_from(pending.len()).unwrap_or(u32::MAX);
        return Ok(());
    }
    let (heads, nodes) = graph_in(tx, game)?;
    let outcome = reduce_heads(&game, &heads, &nodes);
    if matches!(outcome, HeadsOutcome::Waiting { .. }) {
        report.deferred += u32::try_from(pending.len()).unwrap_or(u32::MAX);
        return Ok(());
    }
    for seq in pending {
        mark_applied_in(tx, *seq)?;
    }
    report.applied += u32::try_from(pending.len()).unwrap_or(u32::MAX);
    match outcome {
        HeadsOutcome::Conflict { id, heads: tips } => {
            let added = tx.execute(
                "INSERT OR IGNORE INTO save_conflicts (id, game_id, heads, detected_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    id,
                    key,
                    serde_json::to_string(&tips)?,
                    time_to_text(chrono::Utc::now())
                ],
            )?;
            if added > 0 {
                report.conflicts_detected.push(id.clone());
            }
            clear_in(tx, &key, Some(&id), report)?;
        }
        HeadsOutcome::Single { node } => {
            clear_in(tx, &key, None, report)?;
            let own = heads.get(&device_in(tx)?).cloned();
            if own.as_deref() != Some(node.as_str()) {
                report.fast_forwards.push(FastForward {
                    game_id: game,
                    node,
                    own_head: own,
                });
            }
        }
        HeadsOutcome::NoHeads | HeadsOutcome::Waiting { .. } => {}
    }
    Ok(())
}

/// Removes the game's conflicts other than `keep`.
fn clear_in(
    tx: &Transaction<'_>,
    game: &str,
    keep: Option<&str>,
    report: &mut MergeReport,
) -> Result<()> {
    let mut statement =
        tx.prepare("SELECT id FROM save_conflicts WHERE game_id = ?1 AND id IS NOT ?2")?;
    let gone: Vec<String> = statement
        .query_map(params![game, keep], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for id in gone {
        tx.execute("DELETE FROM save_conflicts WHERE id = ?1", [&id])?;
        report.conflicts_cleared.push(id);
    }
    Ok(())
}

#[cfg(test)]
#[path = "merge_saves_tests.rs"]
mod tests;
