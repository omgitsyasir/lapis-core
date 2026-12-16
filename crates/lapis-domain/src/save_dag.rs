//! Reducing the save heads of every device over the node graph (`protocol/v1/lapis-sync.md`
//! §3.6). Pure: the caller reads heads and nodes from the op log.

use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;

use crate::Hlc;

/// What the graph says about one save node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeInfo {
    pub parents: Vec<String>,
    /// The `(hlc, deviceId)` of the node's op, for the sibling-merge tie-break.
    pub order: (Hlc, String),
}

/// What the heads of all devices add up to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadsOutcome {
    /// No device has a head.
    NoHeads,
    /// A head or one of its ancestors is not known yet; nothing can be decided.
    Waiting { missing: BTreeSet<String> },
    /// One history: every other head is part of it.
    Single { node: String },
    /// Histories that diverged.
    Conflict { id: String, heads: Vec<String> },
}

/// The id of a conflict between `heads`: `sc_` and the first 32 hex digits of the BLAKE3 of
/// `<gameId, lowercase hyphenated>\n<head1>\n<head2>...`, heads sorted, no trailing newline.
pub fn conflict_id(game_id: &Uuid, heads: &[String]) -> String {
    let mut heads = heads.to_vec();
    heads.sort();
    let mut text = game_id.hyphenated().to_string();
    for head in &heads {
        text.push('\n');
        text.push_str(head);
    }
    let hex = blake3::hash(text.as_bytes()).to_hex();
    format!("sc_{}", &hex.as_str()[..32])
}

/// `head` and every ancestor of it, plus the ones `nodes` doesn't know.
fn history(
    head: &str,
    nodes: &BTreeMap<String, NodeInfo>,
    missing: &mut BTreeSet<String>,
) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![head.to_owned()];
    while let Some(id) = stack.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        match nodes.get(&id) {
            Some(node) => stack.extend(node.parents.iter().cloned()),
            None => {
                missing.insert(id);
            }
        }
    }
    seen
}

/// Reduces the newest head of each device (`heads`: device to node) over `nodes`: heads that
/// are part of another head's history drop out, sibling merge nodes (the same two or more
/// parents) collapse to the newest, what is left is one history or a conflict.
pub fn reduce_heads(
    game_id: &Uuid,
    heads: &BTreeMap<String, String>,
    nodes: &BTreeMap<String, NodeInfo>,
) -> HeadsOutcome {
    let distinct: BTreeSet<&String> = heads.values().collect();
    if distinct.is_empty() {
        return HeadsOutcome::NoHeads;
    }
    let mut missing = BTreeSet::new();
    let histories: BTreeMap<&String, BTreeSet<String>> = distinct
        .iter()
        .map(|head| (*head, history(head, nodes, &mut missing)))
        .collect();
    if !missing.is_empty() {
        return HeadsOutcome::Waiting { missing };
    }
    let tips: Vec<&String> = distinct
        .iter()
        .copied()
        .filter(|head| {
            !histories
                .iter()
                .any(|(other, past)| other != head && past.contains(*head))
        })
        .collect();

    // Sibling merge nodes: the same set of two or more parents.
    let mut groups: BTreeMap<Vec<&String>, Vec<&String>> = BTreeMap::new();
    let mut kept: Vec<&String> = Vec::new();
    for tip in tips {
        let Some(node) = nodes.get(tip) else { continue };
        let parents: BTreeSet<&String> = node.parents.iter().collect();
        if parents.len() >= 2 {
            groups
                .entry(parents.into_iter().collect())
                .or_default()
                .push(tip);
        } else {
            kept.push(tip);
        }
    }
    for group in groups.into_values() {
        let newest = group.into_iter().max_by(|a, b| {
            nodes
                .get(*a)
                .map(|n| &n.order)
                .cmp(&nodes.get(*b).map(|n| &n.order))
        });
        kept.extend(newest);
    }
    let mut kept: Vec<String> = kept.into_iter().cloned().collect();
    kept.sort();
    match kept.len() {
        0 => HeadsOutcome::NoHeads,
        1 => HeadsOutcome::Single {
            node: kept.remove(0),
        },
        _ => HeadsOutcome::Conflict {
            id: conflict_id(game_id, &kept),
            heads: kept,
        },
    }
}

#[cfg(test)]
#[path = "save_dag_tests.rs"]
mod tests;
