//! Changes a host makes to the library: editing a record, and adopting files already on disk.

use lapis_domain::{GameEntity, GameState, TransferJob, assign_action_ids};
use rusqlite::Transaction;
use uuid::Uuid;

use crate::folders::RealPaths;
use crate::games::{game_in, upsert_game_in};
use crate::transfer_queue::add_sources;
use crate::transfers::{SELECT, read_job};
use crate::uninstall::not_busy;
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
            not_busy(tx, id)?;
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

        self.write_resolving(|tx, paths| {
            let found = game_in(tx, "WHERE canonical_id = ?1", &canonical_id)?;
            let record = match found {
                Some(record) => {
                    let id = record.id;
                    not_busy(tx, id)?;
                    let has_job = owning_jobs(tx)?.iter().any(|j| j.game_id == Some(id));
                    if record.is_installed_here() || has_job {
                        return Err(StoreError::GameExists(id));
                    }
                    bind(record, game)?
                }
                None => game.clone(),
            };
            check_install_dir(tx, &record, paths)?;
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

    settle_installed(&mut record)?;
    Ok(record)
}

/// Moves a record whose files are on disk to `Installed` when it can run something, else to
/// `Staged` with [`NEEDS_ACTION`].
pub(crate) fn settle_installed(record: &mut GameEntity) -> Result<()> {
    let state = if record.actions.is_empty() && record.roms.is_empty() {
        GameState::Staged
    } else {
        GameState::Installed
    };
    record.transition_to(state)?;
    record.state_detail = (state == GameState::Staged).then(|| NEEDS_ACTION.to_owned());
    Ok(())
}

/// Jobs whose destination is not free: the active ones, and stopped ones with a half-applied
/// commit, because discarding those can delete the folder.
pub(crate) fn owning_jobs(tx: &Transaction<'_>) -> Result<Vec<TransferJob>> {
    let mut jobs: Vec<TransferJob> = tx
        .prepare(SELECT)?
        .query_and_then([], read_job)?
        .collect::<Result<_>>()?;
    jobs.retain(|j| j.state.is_active() || j.pending_commit.is_some());
    Ok(jobs)
}

/// Refuses an install folder that is, holds or lies in another game's or an owning job's.
pub(crate) fn check_install_dir(
    tx: &Transaction<'_>,
    game: &GameEntity,
    paths: &mut RealPaths,
) -> Result<()> {
    let Some(dir) = &game.install_dir else {
        return Ok(());
    };
    let dir = dir.to_string_lossy();

    let installs: Vec<String> = tx
        .prepare(
            "SELECT install_dir FROM device_installs
                 WHERE install_dir <> '' AND game_id <> ?1",
        )?
        .query_map([game.id.to_string()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let destinations = owning_jobs(tx)?.into_iter().filter_map(|j| j.destination);
    let taken: Vec<String> = installs.into_iter().chain(destinations).collect();
    if paths.overlaps_any(&dir, taken.iter().map(String::as_str)) {
        return Err(StoreError::InstallDirTaken(dir.into_owned()));
    }
    Ok(())
}

#[cfg(test)]
#[path = "editing_tests.rs"]
mod tests;
