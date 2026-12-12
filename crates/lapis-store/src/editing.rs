//! Changes a host makes to the library: editing a record, and adopting files already on disk.

use std::fs;
use std::path::Path;

use lapis_domain::{GameEntity, GameState, TransferJob, assign_action_ids};
use rusqlite::Transaction;
use uuid::Uuid;

use crate::games::{game_in, upsert_game_in};
use crate::transfer_queue::{add_sources, folder_key, overlaps};
use crate::transfers::{SELECT, read_job};
use crate::{NEEDS_ACTION, Result, Store, StoreError};

impl Store {
    /// Changes the stored record in one write transaction, so nothing written in between is
    /// lost. Returns what `edit` returned and the record as written; an error from `edit`
    /// writes nothing. `edit` can't change the record's ids, and never lowers its playtime.
    pub fn edit_game<T>(
        &self,
        id: Uuid,
        edit: impl FnOnce(&mut GameEntity) -> Result<T>,
    ) -> Result<(T, GameEntity)> {
        self.write(|tx| {
            let mut game = game_in(tx, "WHERE id = ?1", &id.to_string())?
                .ok_or_else(|| StoreError::not_found("game", id))?;
            let canonical_id = game.canonical_id.clone();
            let value = edit(&mut game)?;
            game.id = id;
            game.canonical_id = canonical_id;
            assign_action_ids(&mut game.actions);
            upsert_game_in(tx, &game)?;
            Ok((value, game))
        })
    }

    /// Records an install that is already on disk. A new canonical id gets `game` as it is.
    /// A record with no install and no transfer that still owns files takes over the install,
    /// keeping what it knows and filling its gaps from `game`. Returns the record's id.
    pub fn adopt_game(&self, game: &GameEntity) -> Result<Uuid> {
        let canonical_id = game.canonical_id.to_string();

        self.write(|tx| {
            let found = game_in(tx, "WHERE canonical_id = ?1", &canonical_id)?;
            let record = match found {
                Some(record) => {
                    let id = record.id;
                    let has_job = owning_jobs(tx)?.iter().any(|j| j.game_id == Some(id));
                    if record.is_installed_here() || has_job {
                        return Err(StoreError::GameExists(id));
                    }
                    bind(record, game)?
                }
                None => game.clone(),
            };
            check_install_dir(tx, &record)?;
            upsert_game_in(tx, &record)
        })
    }
}

/// `record` with the install of `new`.
fn bind(mut record: GameEntity, new: &GameEntity) -> Result<GameEntity> {
    record.install_dir.clone_from(&new.install_dir);
    record.install_size_bytes = new.install_size_bytes;
    record.install_origin = new.install_origin;
    record.tree_hash.clone_from(&new.tree_hash);
    // Nobody knows which build an adopted folder holds.
    record.version.clone_from(&new.version);
    record.overlay.clone_from(&new.overlay);

    let protection = record.metadata.protection.merge(&new.metadata.protection);
    record.metadata.fill_from(&new.metadata);
    record.metadata.protection = protection;
    add_sources(&mut record, &new.sources);
    if record.actions.is_empty() {
        record.actions.clone_from(&new.actions);
    }
    if record.roms.is_empty() {
        record.roms.clone_from(&new.roms);
    }
    if record.save_paths.is_empty() {
        record.save_paths.clone_from(&new.save_paths);
    }
    if record.artwork.images.is_empty() {
        record.artwork.clone_from(&new.artwork);
    }

    let state = if record.actions.is_empty() && record.roms.is_empty() {
        GameState::Staged
    } else {
        GameState::Installed
    };
    record.transition_to(state)?;
    record.state_detail = (state == GameState::Staged).then(|| NEEDS_ACTION.to_owned());
    Ok(record)
}

/// Jobs whose destination is not free: the active ones, and stopped ones with a half-applied
/// commit, because discarding those can delete the folder.
fn owning_jobs(tx: &Transaction<'_>) -> Result<Vec<TransferJob>> {
    let mut jobs: Vec<TransferJob> = tx
        .prepare(SELECT)?
        .query_and_then([], read_job)?
        .collect::<Result<_>>()?;
    jobs.retain(|j| j.state.is_active() || j.pending_commit.is_some());
    Ok(jobs)
}

/// `folder_key` of where `path` really is: links are resolved in its longest existing
/// ancestor, and the rest is kept as written.
fn real_key(path: &str) -> Vec<String> {
    let path = Path::new(path);
    let real = path.ancestors().find_map(|ancestor| {
        let base = fs::canonicalize(ancestor).ok()?;
        Some(base.join(path.strip_prefix(ancestor).ok()?))
    });
    folder_key(&real.as_deref().unwrap_or(path).to_string_lossy())
}

/// Refuses an install folder that is, holds or lies in another game's or an owning job's.
fn check_install_dir(tx: &Transaction<'_>, game: &GameEntity) -> Result<()> {
    let Some(dir) = &game.install_dir else {
        return Ok(());
    };
    let dir = dir.to_string_lossy();
    let wanted = real_key(&dir);

    let installs: Vec<String> = tx
        .prepare("SELECT install_dir FROM games WHERE install_dir <> '' AND id <> ?1")?
        .query_map([game.id.to_string()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let destinations = owning_jobs(tx)?.into_iter().filter_map(|j| j.destination);
    let mut taken = installs.into_iter().chain(destinations);
    if taken.any(|other| overlaps(&wanted, &real_key(&other))) {
        return Err(StoreError::InstallDirTaken(dir.into_owned()));
    }
    Ok(())
}

#[cfg(test)]
#[path = "editing_tests.rs"]
mod tests;
