//! Which launch actions this device has accepted or rejected (`protocol/v1/lapis-sync.md` §8).
//! An action from another device is code: it stays pending, and cannot be launched, until
//! the player accepts it here. Marks are by fingerprint, so an action that is edited
//! elsewhere is pending again. They live in `action_marks` and are never synced.

use std::collections::{BTreeSet, HashMap};

use chrono::Utc;
use lapis_domain::{LaunchAction, action_fingerprint, assign_action_ids};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::Value;
use uuid::Uuid;

use crate::codec::time_to_text;
use crate::{Result, Store, StoreError};

/// Why an action is waiting for a decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingReason {
    /// This device never saw the action.
    New,
    /// This device decided on an action with this id before; it has changed since.
    Changed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PendingActionRow {
    pub action: LaunchAction,
    /// The device that wrote the record's actions last.
    pub from_device_id: Option<String>,
    pub reason: PendingReason,
}

/// The decision per fingerprint of a game.
fn marks_in(tx: &Transaction<'_>, game: &str) -> Result<HashMap<String, String>> {
    let mut statement =
        tx.prepare("SELECT fingerprint, mark FROM action_marks WHERE game_id = ?1")?;
    let rows = statement.query_map([game], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The actions of a stored record document, with ids.
pub(crate) fn actions_of(document: &str) -> Vec<LaunchAction> {
    let value: Value = serde_json::from_str(document).unwrap_or(Value::Null);
    let mut actions: Vec<LaunchAction> = value
        .get("actions")
        .and_then(|actions| serde_json::from_value(actions.clone()).ok())
        .unwrap_or_default();
    assign_action_ids(&mut actions);
    actions
}

fn mark_in(tx: &Transaction<'_>, game: &str, action: &LaunchAction, mark: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO action_marks (game_id, fingerprint, action_id, mark, marked_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(game_id, fingerprint) DO UPDATE SET
             action_id = excluded.action_id, mark = excluded.mark,
             marked_at = excluded.marked_at",
        params![
            game,
            action_fingerprint(action),
            action.id,
            mark,
            time_to_text(Utc::now())
        ],
    )?;
    Ok(())
}

/// Hides the actions rejected here and flags every other action not accepted here as pending.
pub(crate) fn apply_marks_in(
    tx: &Transaction<'_>,
    game: &mut lapis_domain::GameEntity,
) -> Result<()> {
    let marks = marks_in(tx, &game.id.to_string())?;
    game.actions.retain(|action| {
        marks.get(&action_fingerprint(action)).map(String::as_str) != Some("rejected")
    });
    for action in &mut game.actions {
        let accepted =
            marks.get(&action_fingerprint(action)).map(String::as_str) == Some("accepted");
        action.pending = !accepted;
    }
    Ok(())
}

/// Accepts every new action whose fingerprint the old record did not have: it was created or
/// edited on this device.
pub(crate) fn mark_written_in(
    tx: &Transaction<'_>,
    game: Uuid,
    old: &[LaunchAction],
    new: &[LaunchAction],
) -> Result<()> {
    let before: BTreeSet<String> = old.iter().map(action_fingerprint).collect();
    for action in new {
        if !before.contains(&action_fingerprint(action)) {
            mark_in(tx, &game.to_string(), action, "accepted")?;
        }
    }
    Ok(())
}

/// Puts back the actions of `old` that are hidden here and missing from `new`, so a write of
/// an entity that was read without them never deletes them from the shared record.
pub(crate) fn keep_hidden_in(
    tx: &Transaction<'_>,
    game: Uuid,
    old: &[LaunchAction],
    new: &mut Vec<LaunchAction>,
) -> Result<()> {
    let marks = marks_in(tx, &game.to_string())?;
    for (index, action) in old.iter().enumerate() {
        let hidden = marks.get(&action_fingerprint(action)).map(String::as_str) == Some("rejected");
        if hidden && !new.iter().any(|kept| kept.id == action.id) {
            new.insert(index.min(new.len()), action.clone());
        }
    }
    Ok(())
}

fn record_actions_in(tx: &Transaction<'_>, game: Uuid) -> Result<Vec<LaunchAction>> {
    let document: Option<String> = tx
        .query_row(
            "SELECT document FROM game_records WHERE id = ?1",
            [game.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    document
        .map(|d| actions_of(&d))
        .ok_or_else(|| StoreError::not_found("game", game))
}

/// The device of the newest op that set the record's actions (else the record itself).
fn author_in(tx: &Transaction<'_>, game: Uuid) -> Result<Option<String>> {
    let key = game.to_string();
    for field in ["/actions", ""] {
        let device = tx
            .query_row(
                "SELECT device_id FROM sync_ops WHERE kind = 'game' AND entity = ?1
                 AND field = ?2 AND applied = 1 ORDER BY hlc DESC, device_id DESC LIMIT 1",
                params![key, field],
                |row| row.get(0),
            )
            .optional()?;
        if device.is_some() {
            return Ok(device);
        }
    }
    Ok(None)
}

fn pending_in(tx: &Transaction<'_>, game: Uuid) -> Result<Vec<PendingActionRow>> {
    let marks = marks_in(tx, &game.to_string())?;
    let known: BTreeSet<String> = tx
        .prepare("SELECT action_id FROM action_marks WHERE game_id = ?1")?
        .query_map([game.to_string()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let author = author_in(tx, game)?;
    Ok(record_actions_in(tx, game)?
        .into_iter()
        .filter(|action| !marks.contains_key(&action_fingerprint(action)))
        .map(|action| PendingActionRow {
            reason: if known.contains(&action.id) {
                PendingReason::Changed
            } else {
                PendingReason::New
            },
            from_device_id: author.clone(),
            action,
        })
        .collect())
}

fn decide(store: &Store, game: Uuid, ids: &[String], mark: &str) -> Result<()> {
    store.write(|tx| {
        let pending = pending_in(tx, game)?;
        let mut chosen = Vec::new();
        for id in ids {
            match pending.iter().find(|row| row.action.id == *id) {
                Some(row) => chosen.push(&row.action),
                None => return Err(StoreError::not_found("pending action", id)),
            }
        }
        for action in chosen {
            mark_in(tx, &game.to_string(), action, mark)?;
        }
        Ok(())
    })
}

impl Store {
    /// The actions of `game` that wait for this device's decision.
    pub fn pending_actions(&self, game: Uuid) -> Result<Vec<PendingActionRow>> {
        self.read(|tx| pending_in(tx, game))
    }

    /// Accepts pending actions by id: they can be launched here. Every id must name a pending
    /// action, else nothing is written.
    pub fn accept_actions(&self, game: Uuid, ids: &[String]) -> Result<()> {
        decide(self, game, ids, "accepted")
    }

    /// Rejects pending actions by id: they are hidden here and stay in the shared record.
    pub fn reject_actions(&self, game: Uuid, ids: &[String]) -> Result<()> {
        decide(self, game, ids, "rejected")
    }
}

#[cfg(test)]
#[path = "action_marks_tests.rs"]
mod tests;
