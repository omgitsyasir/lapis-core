//! The `transfer_jobs` table. The job is a JSON document; the queried fields are columns.

use chrono::{DateTime, Utc};
use lapis_domain::{GameState, TransferJob, TransferKind, TransferState};
use rusqlite::{OptionalExtension, Row, Transaction, params};
use uuid::Uuid;

use crate::codec::{enum_from_text, enum_to_text, time_to_text, uuid_from_text};
use crate::games::{game_in, upsert_game_in};
use crate::transfer_settle::keep_needs_action;
use crate::{Result, Store};

pub(crate) const SELECT: &str = "SELECT game_id, document FROM transfer_jobs";
pub(crate) const ACTIVE: &str = "state IN ('Queued', 'Running', 'Paused')";

impl Store {
    /// Inserts or replaces the job. A change of state must be a legal transition from the
    /// stored one, so save after each step rather than skipping states.
    pub fn save_transfer(&self, job: &TransferJob) -> Result<()> {
        self.write(|tx| {
            let stored: Option<String> = tx
                .query_row(
                    "SELECT state FROM transfer_jobs WHERE id = ?1",
                    [job.id.to_string()],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(stored) = stored {
                enum_from_text::<TransferState>("transfer_jobs.state", &stored)?
                    .transition(job.state)?;
            }
            write_job(tx, job)
        })
    }

    pub fn transfer(&self, id: Uuid) -> Result<Option<TransferJob>> {
        self.read(|tx| {
            tx.prepare(&format!("{SELECT} WHERE id = ?1"))?
                .query_and_then([id.to_string()], read_job)?
                .next()
                .transpose()
        })
    }

    /// The newest jobs first, optionally of one kind.
    pub fn transfers(&self, kind: Option<TransferKind>, limit: u32) -> Result<Vec<TransferJob>> {
        let kind = kind
            .map(|k| enum_to_text("transfer_jobs.kind", &k))
            .transpose()?;

        self.read(|tx| {
            tx.prepare(&format!(
                "{SELECT} WHERE ?1 IS NULL OR kind = ?1 ORDER BY created_at DESC LIMIT ?2"
            ))?
            .query_and_then(params![kind, limit], read_job)?
            .collect()
        })
    }

    pub fn delete_transfer(&self, id: Uuid) -> Result<bool> {
        self.write(|tx| {
            Ok(tx.execute("DELETE FROM transfer_jobs WHERE id = ?1", [id.to_string()])? > 0)
        })
    }

    /// Keeps the newest `keep` inactive jobs; active ones always stay.
    pub fn prune_transfers(&self, keep: u32) -> Result<usize> {
        self.write(|tx| {
            Ok(tx.execute(
                &format!(
                    "DELETE FROM transfer_jobs WHERE id IN (
                         SELECT id FROM transfer_jobs WHERE NOT {ACTIVE}
                         ORDER BY created_at DESC LIMIT -1 OFFSET ?1)"
                ),
                [keep],
            )?)
        })
    }

    /// Call on startup: every job still marked active was cut off. Their games go back to
    /// where they were, and no game is left waiting on a transfer that isn't there.
    pub fn mark_transfers_interrupted(&self, now: DateTime<Utc>) -> Result<usize> {
        self.write(|tx| {
            let jobs: Vec<TransferJob> = tx
                .prepare(&format!("{SELECT} WHERE {ACTIVE}"))?
                .query_and_then([], read_job)?
                .collect::<Result<_>>()?;
            let count = jobs.len();

            for mut job in jobs {
                job.transition_to(TransferState::Interrupted, now)?;
                write_job(tx, &job)?;
                if let Some(id) = job.game_id {
                    let previous = job.previous_game_state.unwrap_or(GameState::Catalog);
                    revert_transferring(tx, id, previous)?;
                }
            }
            let orphans: Vec<String> = tx
                .prepare(
                    "SELECT game_id FROM device_installs WHERE state IN ('Queued', 'Transferring')",
                )?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in orphans {
                let id = uuid_from_text("device_installs.game_id", &id)?;
                revert_transferring(tx, id, GameState::Catalog)?;
            }
            Ok(count)
        })
    }
}

/// Moves a game that is queued or transferring to `to`; any other game is left alone.
fn revert_transferring(tx: &Transaction<'_>, id: Uuid, to: GameState) -> Result<()> {
    let Some(mut game) = game_in(tx, "WHERE id = ?1", &id.to_string())? else {
        return Ok(());
    };
    if game.state.is_transferring() {
        game.transition_to(to)?;
        keep_needs_action(&mut game);
        upsert_game_in(tx, &game)?;
    }
    Ok(())
}

pub(crate) fn write_job(tx: &Transaction<'_>, job: &TransferJob) -> Result<()> {
    tx.execute(
        "INSERT INTO transfer_jobs (id, kind, state, game_id, document, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(id) DO UPDATE SET
             kind = excluded.kind, state = excluded.state, game_id = excluded.game_id,
             document = excluded.document, updated_at = excluded.updated_at",
        params![
            job.id.to_string(),
            enum_to_text("transfer_jobs.kind", &job.kind)?,
            enum_to_text("transfer_jobs.state", &job.state)?,
            job.game_id.map(|id| id.to_string()),
            serde_json::to_string(job)?,
            time_to_text(job.created_at),
            time_to_text(job.updated_at),
        ],
    )?;
    Ok(())
}

pub(crate) fn read_job(row: &Row<'_>) -> Result<TransferJob> {
    let mut job: TransferJob = serde_json::from_str(&row.get::<_, String>("document")?)?;
    // The column is cleared when the game is deleted.
    job.game_id = row
        .get::<_, Option<String>>("game_id")?
        .map(|id| uuid_from_text("transfer_jobs.game_id", &id))
        .transpose()?;
    Ok(job)
}

#[cfg(test)]
#[path = "transfers_tests.rs"]
mod tests;
