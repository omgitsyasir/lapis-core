//! Putting a transfer on the queue: the job and its game record change together.

use chrono::{DateTime, Utc};
use lapis_domain::{GameEntity, GameSource, GameState, InstallOrigin, TransferJob, TransferState};
use rusqlite::{Transaction, params};
use uuid::Uuid;

use crate::games::{game_in, upsert_game_in};
use crate::transfers::{ACTIVE, SELECT, read_job, write_job};
use crate::{Result, Store, StoreError};

#[derive(Debug, Clone, PartialEq)]
pub enum Enqueued {
    Created(TransferJob),
    /// The game already had an active job; nothing changed.
    AlreadyActive(TransferJob),
}

impl Store {
    /// Queues `job` for the record with `game`'s canonical id, inserting `game` if there is
    /// none. Sources of `game` that the record lacks are added to it.
    pub fn enqueue_transfer(&self, game: &GameEntity, job: TransferJob) -> Result<Enqueued> {
        let canonical_id = game.canonical_id.to_string();

        self.write(|tx| {
            let mut job = job;
            let found = game_in(tx, "WHERE canonical_id = ?1", &canonical_id)?;
            let mut record = match found {
                Some(record) => record,
                None => {
                    let id = upsert_game_in(tx, game)?;
                    job.record_created = true;
                    GameEntity { id, ..game.clone() }
                }
            };
            if let Some(active) = active_job(tx, record.id, job.id)? {
                return Ok(Enqueued::AlreadyActive(active));
            }
            check_destination(tx, &record, &job)?;

            add_sources(&mut record, &game.sources);
            job.previous_game_state = resting(record.state);
            record.transition_to(GameState::Queued)?;
            upsert_game_in(tx, &record)?;

            job.game_id = Some(record.id);
            job.canonical_id = Some(record.canonical_id.clone());
            write_job(tx, &job)?;
            Ok(Enqueued::Created(job))
        })
    }

    /// Puts a paused or stopped job back on the queue.
    pub fn resume_transfer(&self, id: Uuid, now: DateTime<Utc>) -> Result<TransferJob> {
        self.write(|tx| {
            let mut job = job_in(tx, id)?.ok_or_else(|| StoreError::not_found("transfer", id))?;
            let paused = job.state == TransferState::Paused;
            if !(paused || job.can_resume()) {
                return Err(StoreError::NotResumable(id));
            }
            let game_id = job
                .game_id
                .ok_or_else(|| StoreError::not_found("game of transfer", id))?;
            let mut game = game_in(tx, "WHERE id = ?1", &game_id.to_string())?
                .ok_or_else(|| StoreError::not_found("game", game_id))?;
            if let Some(active) = active_job(tx, game_id, id)? {
                return Err(StoreError::TransferActive(active.id));
            }
            check_destination(tx, &game, &job)?;

            if !paused && job.pending_commit.is_none() {
                job.previous_game_state = resting(game.state);
            }
            job.transition_to(TransferState::Queued, now)?;
            game.transition_to(GameState::Queued)?;
            // A paused game is already queued, so the transition keeps its detail.
            game.state_detail = None;
            upsert_game_in(tx, &game)?;
            write_job(tx, &job)?;
            Ok(job)
        })
    }
}

/// Adds the sources the record lacks.
pub(crate) fn add_sources(record: &mut GameEntity, sources: &[GameSource]) {
    for source in sources {
        let known = record.sources.iter().any(|s| {
            s.kind == source.kind
                && s.driver_key == source.driver_key
                && s.scope == source.scope
                && s.external_key == source.external_key
        });
        if !known {
            record.sources.push(source.clone());
        }
    }
}

pub(crate) fn job_in(tx: &Transaction<'_>, id: Uuid) -> Result<Option<TransferJob>> {
    tx.prepare(&format!("{SELECT} WHERE id = ?1"))?
        .query_and_then([id.to_string()], read_job)?
        .next()
        .transpose()
}

/// The state to restore later; a game already waiting on a transfer has none.
fn resting(state: GameState) -> Option<GameState> {
    (!state.is_transferring()).then_some(state)
}

pub(crate) fn active_job(
    tx: &Transaction<'_>,
    game: Uuid,
    except: Uuid,
) -> Result<Option<TransferJob>> {
    tx.prepare(&format!(
        "{SELECT} WHERE game_id = ?1 AND id <> ?2 AND {ACTIVE}"
    ))?
    .query_and_then(params![game.to_string(), except.to_string()], read_job)?
    .next()
    .transpose()
}

/// Refuses a destination that overlaps another game or active job, or that would leave the
/// game's existing files behind, and any transfer over files the user added by hand.
fn check_destination(tx: &Transaction<'_>, game: &GameEntity, job: &TransferJob) -> Result<()> {
    let has_files = game.state.has_files() || game.state == GameState::Broken;
    if has_files
        && game.install_origin == InstallOrigin::Adopted
        && let Some(dir) = &game.install_dir
    {
        return Err(StoreError::InstallAdopted(dir.clone()));
    }
    let Some(destination) = &job.destination else {
        return Ok(());
    };
    let wanted = folder_key(destination);

    let installs: Vec<String> = tx
        .prepare("SELECT install_dir FROM games WHERE install_dir <> '' AND id <> ?1")?
        .query_map([game.id.to_string()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let others: Vec<TransferJob> = tx
        .prepare(&format!("{SELECT} WHERE id <> ?1 AND {ACTIVE}"))?
        .query_and_then([job.id.to_string()], read_job)?
        .collect::<Result<_>>()?;
    let mut taken = installs
        .iter()
        .map(String::as_str)
        .chain(others.iter().filter_map(|j| j.destination.as_deref()));
    if taken.any(|other| overlaps(&wanted, &folder_key(other))) {
        return Err(StoreError::DestinationTaken(destination.clone()));
    }

    match &game.install_dir {
        Some(dir)
            if has_files
                && !dir.as_os_str().is_empty()
                && folder_key(&dir.to_string_lossy()) != wanted =>
        {
            Err(StoreError::InstallElsewhere(dir.clone()))
        }
        _ => Ok(()),
    }
}

/// The folder's segments, compared without case or separator style.
pub(crate) fn folder_key(path: &str) -> Vec<String> {
    let unified = path.replace('\\', "/");
    let root = if unified.starts_with('/') { "/" } else { "" };
    std::iter::once(root)
        .chain(unified.split('/').filter(|s| !s.is_empty() && *s != "."))
        .map(str::to_lowercase)
        .collect()
}

/// Equal, or one inside the other.
pub(crate) fn overlaps(a: &[String], b: &[String]) -> bool {
    a.iter().zip(b).all(|(x, y)| x == y)
}

#[cfg(test)]
#[path = "transfer_queue_tests.rs"]
mod tests;
