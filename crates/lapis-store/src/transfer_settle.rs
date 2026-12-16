//! Writes made while a transfer lives and when it stops.

use chrono::Utc;
use lapis_domain::{CoreError, GameEntity, GameState, OverlayState, TransferJob, TransferState};
use rusqlite::params;
use uuid::Uuid;

use crate::games::{game_in, upsert_game_in};
use crate::op_emit::game_tombstone_in;
use crate::transfer_queue::job_in;
use crate::transfers::write_job;
use crate::{NEEDS_ACTION, Result, Store, StoreError};

/// The game side of [`Store::settle_transfer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameSettle {
    pub state: GameState,
    pub detail: Option<String>,
    /// The overlay files were removed from disk.
    pub clear_overlay: bool,
}

/// What a running job reports while files arrive.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TransferProgressUpdate {
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub bytes_per_second: Option<f64>,
    pub log_tail: Vec<String>,
    pub driver_state: Option<String>,
    /// Of the download step.
    pub step_progress: Option<f64>,
}

impl Store {
    /// Writes an existing job and its game's state together. A job whose game was deleted
    /// only writes the job.
    pub fn settle_transfer(&self, job: &TransferJob, game: Option<&GameSettle>) -> Result<()> {
        self.write(|tx| {
            let stored =
                job_in(tx, job.id)?.ok_or_else(|| StoreError::not_found("transfer", job.id))?;
            stored.state.transition(job.state)?;
            let mut job = job.clone();
            job.game_id = stored.game_id;
            write_job(tx, &job)?;

            let (Some(settle), Some(game_id)) = (game, job.game_id) else {
                return Ok(());
            };
            let Some(mut game) = game_in(tx, "WHERE id = ?1", &game_id.to_string())? else {
                return Ok(());
            };
            game.transition_to(settle.state)?;
            game.state_detail.clone_from(&settle.detail);
            keep_needs_action(&mut game);
            if settle.clear_overlay {
                game.overlay = OverlayState::default();
            }
            upsert_game_in(tx, &game)?;
            Ok(())
        })
    }

    /// Records progress of a running job. Returns `false`, changing nothing, for any other,
    /// so a late tick can't undo a pause or cancel.
    pub fn update_transfer_progress(
        &self,
        id: Uuid,
        update: &TransferProgressUpdate,
    ) -> Result<bool> {
        self.write(|tx| {
            let Some(mut job) = job_in(tx, id)? else {
                return Ok(false);
            };
            if job.state != TransferState::Running {
                return Ok(false);
            }
            job.bytes_done = update.bytes_done;
            job.bytes_total = update.bytes_total;
            job.bytes_per_second = update.bytes_per_second;
            job.log_tail.clone_from(&update.log_tail);
            job.driver_state.clone_from(&update.driver_state);
            if let Some(step) = job.steps.first_mut() {
                step.progress = update.step_progress;
            }
            job.updated_at = Utc::now();
            write_job(tx, &job)?;
            Ok(true)
        })
    }

    /// Deletes a stopped job, and the game record it created if that record never got files
    /// and no other job refers to it. Returns whether there was a job.
    pub fn discard_transfer(&self, id: Uuid) -> Result<bool> {
        self.write(|tx| {
            let Some(job) = job_in(tx, id)? else {
                return Ok(false);
            };
            if job.state.is_active() {
                return Err(StoreError::TransferActive(id));
            }
            tx.execute("DELETE FROM transfer_jobs WHERE id = ?1", [id.to_string()])?;
            if let (true, Some(game_id)) = (job.record_created, job.game_id) {
                let key = game_id.to_string();
                let deleted = tx.execute(
                    "DELETE FROM game_records WHERE id = ?1
                         AND NOT EXISTS (SELECT 1 FROM device_installs
                             WHERE game_id = ?1 AND COALESCE(install_dir, '') <> '')
                         AND NOT EXISTS (SELECT 1 FROM transfer_jobs WHERE game_id = ?1)
                         AND NOT EXISTS (SELECT 1 FROM uninstalls WHERE game_id = ?1)",
                    [&key],
                )?;
                if deleted > 0 {
                    game_tombstone_in(tx, &key)?;
                }
            }
            Ok(true)
        })
    }

    /// Keeps the newest `keep` completed jobs; every other job stays.
    pub fn prune_completed_transfers(&self, keep: u32) -> Result<usize> {
        self.write(|tx| {
            Ok(tx.execute(
                "DELETE FROM transfer_jobs WHERE id IN (
                     SELECT id FROM transfer_jobs WHERE state = 'Completed'
                     ORDER BY created_at DESC LIMIT -1 OFFSET ?1)",
                params![keep],
            )?)
        })
    }
}

/// A game that goes back to `Staged` with nothing to run still says why.
pub(crate) fn keep_needs_action(game: &mut GameEntity) {
    let nothing = game.actions.is_empty() && game.roms.is_empty();
    if game.state == GameState::Staged && game.state_detail.is_none() && nothing {
        game.state_detail = Some(NEEDS_ACTION.to_owned());
    }
}

/// The error for a job that isn't where an operation needs it.
pub(crate) fn wrong_state(from: TransferState, to: TransferState) -> StoreError {
    StoreError::Domain(CoreError::InvalidTransferTransition { from, to })
}

#[cfg(test)]
#[path = "transfer_settle_tests.rs"]
mod tests;
