//! Recomputing one game record from its ops (`protocol/v1/lapis-sync.md` §3.1). Nothing here
//! appends an op for a value that arrived from elsewhere: the one exception is the create that
//! keeps a game installed here when another device deleted it.

use chrono::Utc;
use lapis_domain::{
    GameRecord, GameState, OpChange, OpKind, USER_MEDIA_FIELDS, fields_document, game_fields,
};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::codec::{enum_from_text, time_to_text};
use crate::merge_game_doc::{check_field, localise, winning_fields, with_field};
use crate::merge_lww::{Candidate, candidates_in, unapply_dependents_in, winner};
use crate::merge_report::{DroppedValue, MergeReport};
use crate::op_emit::record_value;
use crate::op_log::append_local_in;
use crate::{Result, StoreError};

/// What [`materialize_game_in`] found out for the passes that follow it.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Materialized {
    /// The record is new here or has another `canonicalId`: it may be a second record of a game.
    pub identity_changed: bool,
}

/// Brings the stored record of `id` in line with the applied game ops.
pub(crate) fn materialize_game_in(
    tx: &Transaction<'_>,
    id: Uuid,
    report: &mut MergeReport,
) -> Result<Materialized> {
    // A kept delete makes the record live, so the second round always ends.
    for _ in 0..2 {
        match round(tx, id, report)? {
            Round::Done(done) => return Ok(done),
            Round::Kept => continue,
        }
    }
    Ok(Materialized::default())
}

enum Round {
    Done(Materialized),
    Kept,
}

fn round(tx: &Transaction<'_>, id: Uuid, report: &mut MergeReport) -> Result<Round> {
    let key = id.to_string();
    let candidates = candidates_in(tx, OpKind::Game, &key)?;
    let tombstone = winner(
        candidates
            .iter()
            .filter(|c| c.field.is_empty() && c.value().is_none()),
    )
    .map(|c| c.order.clone());
    let create = winner(
        candidates
            .iter()
            .filter(|c| c.field.is_empty() && c.value().is_some()),
    );
    let stored: Option<(String, String)> = tx
        .query_row(
            "SELECT document, canonical_id FROM game_records WHERE id = ?1",
            [&key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;

    let live = create.filter(|c| tombstone.as_ref().is_none_or(|t| &c.order > t));
    let Some(create) = live else {
        return deleted(tx, id, stored.map(|(document, _)| document), report);
    };
    let done = write_record(
        tx,
        id,
        &candidates,
        create,
        tombstone.as_ref(),
        stored,
        report,
    )?;
    Ok(Round::Done(done))
}

/// The record is deleted by the ops: removed, unless it has files or a transfer here.
fn deleted(
    tx: &Transaction<'_>,
    id: Uuid,
    stored: Option<String>,
    report: &mut MergeReport,
) -> Result<Round> {
    let Some(document) = stored else {
        return Ok(Round::Done(Materialized::default()));
    };
    let key = id.to_string();
    let state: Option<String> = tx
        .query_row(
            "SELECT state FROM device_installs WHERE game_id = ?1",
            [&key],
            |row| row.get(0),
        )
        .optional()?;
    let state = state
        .map(|state| enum_from_text::<GameState>("device_installs.state", &state))
        .transpose()?;
    if state.is_some_and(|state| !matches!(state, GameState::Catalog | GameState::Available)) {
        let fields = game_fields(&record_value(&document)?);
        let value = fields_document(&fields);
        append_local_in(tx, OpKind::Game, &key, "", OpChange::Set(value))?;
        report.kept_deletes.push(id);
        return Ok(Round::Kept);
    }
    tx.execute("DELETE FROM game_records WHERE id = ?1", [&key])?;
    unapply_dependents_in(tx, &key)?;
    report.removed_games.insert(id);
    report.changed_games.remove(&id);
    Ok(Round::Done(Materialized::default()))
}

fn write_record(
    tx: &Transaction<'_>,
    id: Uuid,
    candidates: &[Candidate],
    create: &Candidate,
    tombstone: Option<&crate::merge_lww::Order>,
    stored: Option<(String, String)>,
    report: &mut MergeReport,
) -> Result<Materialized> {
    let old_document = stored.as_ref().map(|(document, _)| document.as_str());
    let base: Value = match old_document {
        Some(text) => serde_json::from_str(text)?,
        None => json!({ "id": id.to_string() }),
    };
    let current = game_fields(&base);
    let now = Utc::now();

    let mut document = base.clone();
    for (field, want) in winning_fields(candidates, create, tombstone) {
        if current.get(&field) == want.as_ref() {
            continue;
        }
        let checked = localise(id, &field, want)
            .map(|want| with_field(&document, &field, want.as_ref()))
            .and_then(|changed| check_field(&changed, &field, now).map(|()| changed));
        match checked {
            Ok(changed) => {
                if USER_MEDIA_FIELDS.contains(&field.as_str()) {
                    report.media_changed.insert(id);
                }
                document = changed;
            }
            Err(reason) => report.dropped.push(DroppedValue {
                game_id: id,
                field,
                reason,
            }),
        }
    }

    let Ok(record) = serde_json::from_value::<GameRecord>(document) else {
        // No valid canonicalId or title yet: it completes when that op arrives.
        report.waiting_games.insert(id);
        return Ok(Materialized::default());
    };
    let text = serde_json::to_string(&record)?;
    let canonical = record.canonical_id.to_string();
    let key = id.to_string();
    let stamp = time_to_text(now);
    match stored {
        None => {
            tx.execute(
                "INSERT INTO game_records (id, canonical_id, title, document, created_at,
                     updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![key, canonical, record.title, text, stamp],
            )?;
            report.changed_games.insert(id);
            Ok(Materialized {
                identity_changed: true,
            })
        }
        Some((old, old_canonical)) => {
            if record_value(&old)? == record_value(&text)? && old_canonical == canonical {
                return Ok(Materialized::default());
            }
            tx.execute(
                "UPDATE game_records SET canonical_id = ?2, title = ?3, document = ?4,
                     updated_at = ?5 WHERE id = ?1",
                params![key, canonical, record.title, text, stamp],
            )?;
            report.changed_games.insert(id);
            Ok(Materialized {
                identity_changed: old_canonical != canonical,
            })
        }
    }
}

/// Whether a record is stored here.
pub(crate) fn is_stored(tx: &Transaction<'_>, game: &str) -> Result<bool, StoreError> {
    Ok(tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM game_records WHERE id = ?1)",
        [game],
        |row| row.get(0),
    )?)
}
