//! Installed and latest build ids. They are recorded and compared here, nothing more: the
//! engine has no code that downloads or updates a game.

use chrono::Utc;
use lapis_domain::{
    GameEntity, GameVersion, VersionCheck, VersionSource, check_branch, check_build_id,
    check_depots, check_label,
};
use lapis_extensions::VersionRequest;
use uuid::Uuid;

use crate::engine::Inner;
use crate::error::LibraryError;
use crate::library_error::{game_not_found, version_failure};
use crate::search::{ask_raw, provider};
use crate::{InstalledVersionInput, LapisEngine, Result};

impl LapisEngine {
    /// Records which build is installed, as the player says. Every field is checked first
    /// and nothing changes if one is refused (`version.invalid`); `None` clears it. The
    /// legacy [`set_version`](Self::set_version) stays as the unchecked call.
    pub async fn set_installed_version(
        &self,
        id: Uuid,
        version: Option<InstalledVersionInput>,
    ) -> Result<GameEntity> {
        self.blocking(move |inner| {
            let version = version.map(checked).transpose()?;
            edit(inner, id, move |game| game.version = version)
        })
        .await
    }

    /// Asks the metadata provider of the game's namespace for the latest build id and caches
    /// the answer on the game (`versionCheck`, `availableVersion`). One process per call. A
    /// failed check leaves the cached one as it was.
    pub async fn check_latest_version(&self, id: Uuid) -> Result<VersionCheck> {
        self.run(move |inner| async move {
            let shared = std::sync::Arc::clone(&inner);
            let game = crate::blocking_count::spawn(move || shared.store.game(id)).await??;
            let game = game.ok_or_else(|| game_not_found(id))?;

            let namespace = game.canonical_id.namespace().to_owned();
            let provider = provider(&inner, &namespace).await?;
            let request = VersionRequest {
                canonical_id: game.canonical_id.clone(),
                branch: game.version.as_ref().and_then(|v| v.branch.clone()),
            };
            let latest = ask_raw(&inner, |cancel| {
                let key = &provider.capability;
                inner.sidecars.run_version(key, request, cancel)
            })
            .await?
            .map_err(|e| version_failure(e, &provider.extension))?;

            let shared = std::sync::Arc::clone(&inner);
            let game = crate::blocking_count::spawn(move || {
                let now = Utc::now();
                edit(&shared, id, move |game| {
                    game.version_check = Some(VersionCheck {
                        latest_build_id: latest.build_id.clone(),
                        branch: latest.branch.clone(),
                        depots: latest.depots.clone(),
                        checked_at: now,
                        update_available: false,
                    });
                    game.available_version = Some(GameVersion {
                        build_id: Some(latest.build_id),
                        branch: latest.branch,
                        label: None,
                        updated_at: Some(now),
                        depots: latest.depots,
                        source: Some(VersionSource::Provider),
                    });
                })
            })
            .await??;
            game.version_check
                .ok_or_else(|| LibraryError::MetadataFailed("the check was not kept".into()).into())
        })
        .await
    }
}

fn checked(input: InstalledVersionInput) -> Result<GameVersion, LibraryError> {
    Ok(GameVersion {
        build_id: Some(check_build_id(&input.build_id)?),
        branch: check_branch(input.branch.as_deref())?,
        label: check_label(input.label.as_deref())?,
        depots: check_depots(input.depots)?,
        source: Some(VersionSource::Manual),
        updated_at: Some(Utc::now()),
    })
}

/// Writes the change, announces it and gives the game as a client sees it, with what is
/// derived from the version worked out again.
fn edit(inner: &Inner, id: Uuid, change: impl FnOnce(&mut GameEntity)) -> Result<GameEntity> {
    let ((), game) = inner.store.edit_game(id, |game| {
        change(game);
        Ok(())
    })?;
    inner.changed(id);
    Ok(inner.viewed(game))
}

#[cfg(test)]
#[path = "version_tests.rs"]
mod tests;
