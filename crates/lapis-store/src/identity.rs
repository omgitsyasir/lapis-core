//! A record's canonical identity: adding a record that is only known, and re-linking one.

use lapis_domain::{CanonicalId, GameEntity};
use rusqlite::Transaction;
use uuid::Uuid;

use crate::games::{game_in, upsert_game_in};
use crate::transfers::{SELECT, read_job, write_job};
use crate::uninstall::not_busy;
use crate::{Result, Store, StoreError};

impl Store {
    /// Inserts a record that must be new. Unlike [`upsert_game`](Self::upsert_game) it never
    /// replaces one: a taken canonical id is `CanonicalIdInUse`, a taken id `GameExists`.
    pub fn add_new_game(&self, game: &GameEntity) -> Result<Uuid> {
        self.write(|tx| {
            if let Some(holder) = holder_of(tx, &game.canonical_id)? {
                return Err(in_use(&game.canonical_id, holder));
            }
            if game_in(tx, "WHERE id = ?1", &game.id.to_string())?.is_some() {
                return Err(StoreError::GameExists(game.id));
            }
            upsert_game_in(tx, game)
        })
    }

    /// Changes the canonical id of record `id` to `new`, keeping its Uuid, so everything keyed
    /// by the Uuid stays attached. Returns the record as stored.
    ///
    /// Refused while the game is running or suspended (`AlreadyRunning`), queued or
    /// transferring or has an active job (`TransferActive`), is being uninstalled (`Busy`), or
    /// when another record holds `new` (`CanonicalIdInUse`). Relinking to the id the record
    /// already has writes nothing.
    ///
    /// Nothing else is rewritten besides the stopped (not `Completed`) transfer jobs of the
    /// game, which would otherwise resume under the old id. No setting is keyed by canonical
    /// id: overlay bindings, cache paths, save snapshots, media, sessions, playtime and save
    /// lineage use the record Uuid, and `launch.storeIdentity.<platform>` is per platform.
    /// Metadata, artwork, sources, DLC and user details are kept as they are, for the caller
    /// to refresh.
    pub fn relink_game(&self, id: Uuid, new: &CanonicalId) -> Result<GameEntity> {
        self.write(|tx| {
            let key = id.to_string();
            let mut game = game_in(tx, "WHERE id = ?1", &key)?
                .ok_or_else(|| StoreError::not_found("game", id))?;
            not_busy(tx, id)?;
            if game.state.is_running() {
                return Err(StoreError::AlreadyRunning(id));
            }
            let jobs: Vec<_> = tx
                .prepare(&format!("{SELECT} WHERE game_id = ?1"))?
                .query_and_then([&key], read_job)?
                .collect::<Result<_>>()?;
            if let Some(job) = jobs.iter().find(|j| j.state.is_active()) {
                return Err(StoreError::TransferActive(job.id));
            }
            if game.state.is_transferring() {
                return Err(StoreError::TransferActive(id));
            }
            if game.canonical_id == *new {
                return Ok(game);
            }
            if let Some(holder) = holder_of(tx, new)? {
                return Err(in_use(new, holder));
            }
            game.canonical_id = new.clone();
            upsert_game_in(tx, &game)?;
            for mut job in jobs.into_iter().filter(|j| !is_completed(j)) {
                job.canonical_id = Some(new.clone());
                write_job(tx, &job)?;
            }
            game_in(tx, "WHERE id = ?1", &key)?.ok_or_else(|| StoreError::not_found("game", id))
        })
    }
}

fn is_completed(job: &lapis_domain::TransferJob) -> bool {
    job.state == lapis_domain::TransferState::Completed
}

fn holder_of(tx: &Transaction<'_>, canonical_id: &CanonicalId) -> Result<Option<Uuid>> {
    Ok(game_in(tx, "WHERE canonical_id = ?1", &canonical_id.to_string())?.map(|g| g.id))
}

fn in_use(canonical_id: &CanonicalId, holder: Uuid) -> StoreError {
    StoreError::CanonicalIdInUse {
        canonical_id: canonical_id.to_string(),
        holder,
    }
}

#[cfg(test)]
#[path = "identity_tests.rs"]
mod tests;
