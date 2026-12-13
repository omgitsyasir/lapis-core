//! A game's canonical identity: adding one that is only known, and re-linking one.

use lapis_domain::{CanonicalId, GameEntity, check_title};
use uuid::Uuid;

use crate::error::LibraryError;
use crate::{LapisEngine, Result};
use lapis_store::StoreError;

fn parse(text: &str) -> Result<CanonicalId> {
    Ok(CanonicalId::parse(text).map_err(StoreError::from)?)
}

impl LapisEngine {
    /// Adds a game that is only known (state `Catalog`: no install, no sources), for Search to
    /// Add to Library. An id that is already in the library is refused with `game.idInUse`
    /// instead of returning the existing record: this is a deliberate create, and the existing
    /// record may carry another title or state than the caller expects. The caller already
    /// holds the library list and can open that game. Emits `GameChanged`.
    pub async fn add_catalog_game(
        &self,
        canonical_id: String,
        title: String,
    ) -> Result<GameEntity> {
        self.blocking(move |inner| {
            let canonical_id = parse(&canonical_id)?;
            let title = check_title(&title).map_err(LibraryError::from)?;
            let entity = GameEntity::new(canonical_id, title);
            let id = inner.store.add_new_game(&entity)?;
            let stored = inner
                .store
                .game(id)?
                .ok_or_else(|| crate::library_error::game_not_found(id))?;
            inner.changed(id);
            Ok(inner.viewed(stored))
        })
        .await
    }

    /// Changes the canonical id of game `id`, keeping its Uuid and so everything keyed by it.
    ///
    /// Refused while the game is running or suspended (`game.running`), queued or transferring
    /// or has an active job (`transfer.active`), is being uninstalled (`game.busy`), has a
    /// metadata refresh in flight (`metadata.busy`), or when another game holds the id
    /// (`game.idInUse`). Relinking to the id the game already has succeeds with no write and
    /// no event; otherwise `GameChanged` is emitted.
    ///
    /// No setting is keyed by canonical id, so none is rewritten: overlay bindings, cache
    /// paths, save snapshots, media, sessions, playtime and save lineage are keyed by the
    /// record Uuid, and `launch.storeIdentity.<platform>` is per platform. The game's stopped
    /// transfer jobs (not `Completed`) take the new id so a resume uses it. Metadata, artwork,
    /// sources, DLC and user details are kept as they are: run a metadata refresh afterwards.
    pub async fn relink_game(&self, id: Uuid, new_canonical_id: String) -> Result<GameEntity> {
        self.blocking(move |inner| {
            let new = parse(&new_canonical_id)?;
            if inner.refreshes.is_busy(id) {
                return Err(LibraryError::MetadataBusy(id).into());
            }
            let before = inner.store.game(id)?.map(|g| g.canonical_id);
            let game = inner.store.relink_game(id, &new)?;
            if before.as_ref() != Some(&game.canonical_id) {
                inner.changed(id);
            }
            Ok(inner.viewed(game))
        })
        .await
    }
}

#[cfg(test)]
#[path = "identity_tests.rs"]
mod tests;
