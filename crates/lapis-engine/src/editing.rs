//! Editing what a game's record says.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use lapis_domain::{GameEntity, GameMetadata, GameState, GameVersion, LaunchAction, SavePathRule};
use lapis_fs::safe_relative_path;
use lapis_store::{NEEDS_ACTION, StoreError};
use uuid::Uuid;

use crate::engine::Inner;
use crate::error::LibraryError;
use crate::library::capability_context;
use crate::refresh_wide::too_wide;
use crate::saves::is_platform;
use crate::sync_state::fill_sync;
use crate::{LapisEngine, Result};

impl LapisEngine {
    /// Fills the gaps in the game's metadata. Known DRM and anti-cheat are only added to.
    pub async fn fill_metadata(&self, id: Uuid, metadata: GameMetadata) -> Result<GameEntity> {
        self.blocking(move |inner| {
            inner.edit(id, move |game| {
                let protection = game.metadata.protection.merge(&metadata.protection);
                game.metadata.fill_from(&metadata);
                game.metadata.protection = protection;
                Ok(())
            })
        })
        .await
    }

    /// Replaces the game's metadata. Known DRM and anti-cheat are only added to.
    pub async fn set_metadata(&self, id: Uuid, metadata: GameMetadata) -> Result<GameEntity> {
        self.blocking(move |inner| {
            inner.edit(id, move |game| {
                let protection = game.metadata.protection.merge(&metadata.protection);
                game.metadata = metadata;
                game.metadata.protection = protection;
                Ok(())
            })
        })
        .await
    }

    /// Replaces the game's launch actions. A game left with nothing to run is `Staged`, and
    /// becomes `Installed` again once it has an action.
    pub async fn set_actions(&self, id: Uuid, actions: Vec<LaunchAction>) -> Result<GameEntity> {
        let game = self
            .blocking(move |inner| {
                check_actions(&actions)?;
                inner.edit(id, move |game| {
                    game.actions = actions;
                    follow_actions(game)
                })
            })
            .await?;
        self.auto_process(id);
        Ok(game)
    }

    /// Records which build is installed, or that it isn't known.
    pub async fn set_version(&self, id: Uuid, version: Option<GameVersion>) -> Result<GameEntity> {
        self.blocking(move |inner| {
            inner.edit(id, move |game| {
                game.version = version;
                Ok(())
            })
        })
        .await
    }

    /// Records the newest build on offer, as whoever looked it up says.
    pub async fn set_available_version(
        &self,
        id: Uuid,
        version: Option<GameVersion>,
    ) -> Result<GameEntity> {
        self.blocking(move |inner| {
            inner.edit(id, move |game| {
                game.available_version = version;
                Ok(())
            })
        })
        .await
    }

    /// Replaces where the game keeps its saves. Refused while it runs, suspended or not, or
    /// while a restore of its saves is unfinished, and for a rule that takes in a shared
    /// folder (`rules.tooWide`).
    pub async fn set_save_paths(&self, id: Uuid, rules: Vec<SavePathRule>) -> Result<GameEntity> {
        self.blocking(move |inner| {
            check_new_save_paths(&rules)?;
            let marker = inner.restore_marker(id);
            let (pending, game) = inner.store.edit_game(id, move |game| {
                if game.state.is_running() {
                    return Err(StoreError::AlreadyRunning(id));
                }
                // New rules would strand the restore, whose targets came from the old ones.
                let pending = marker.try_exists()?;
                if !pending {
                    game.save_paths = rules;
                }
                Ok(pending)
            })?;
            if pending {
                return Err(LibraryError::RestorePending(id).into());
            }
            inner.changed(id);
            Ok(inner.viewed(game))
        })
        .await
    }
}

impl Inner {
    /// Writes an edit, announces it and returns the game as a client sees it.
    fn edit(
        &self,
        id: Uuid,
        edit: impl FnOnce(&mut GameEntity) -> lapis_store::Result<()>,
    ) -> Result<GameEntity> {
        let ((), game) = self.store.edit_game(id, edit)?;
        self.changed(id);
        Ok(self.viewed(game))
    }

    /// There while a restore of the game's saves is unfinished.
    pub(crate) fn restore_marker(&self, id: Uuid) -> PathBuf {
        let folder = self.data_dir.join("save-snapshots").join(id.to_string());
        folder.join("restore.json")
    }

    pub(crate) fn viewed(&self, mut game: GameEntity) -> GameEntity {
        game.refresh_capabilities(&capability_context(self));
        fill_sync(self, std::slice::from_mut(&mut game));
        game
    }
}

/// Moves a game between `Installed` and `Staged` as it gains or loses something to run.
pub(crate) fn follow_actions(game: &mut GameEntity) -> lapis_store::Result<()> {
    let to = match game.state {
        GameState::Installed if game.actions.is_empty() && game.roms.is_empty() => {
            GameState::Staged
        }
        GameState::Staged
            if !game.actions.is_empty() && game.state_detail.as_deref() == Some(NEEDS_ACTION) =>
        {
            GameState::Installed
        }
        _ => return Ok(()),
    };
    game.transition_to(to)?;
    game.state_detail = (to == GameState::Staged).then(|| NEEDS_ACTION.to_owned());
    Ok(())
}

pub(crate) fn check_actions(actions: &[LaunchAction]) -> Result<(), LibraryError> {
    let mut ids = HashSet::new();
    for action in actions {
        let invalid = |reason| LibraryError::InvalidAction {
            name: action.name.clone(),
            reason,
        };
        if action.name.trim().is_empty() {
            return Err(invalid("it has no name"));
        }
        if !action.id.is_empty() && !ids.insert(&action.id) {
            return Err(invalid("another action has the same id"));
        }
        if action.executable.trim().is_empty() {
            return Err(invalid("it has no executable"));
        }
        if Path::new(&action.executable).is_absolute() {
            continue;
        }
        let mut relative = action.executable.as_str();
        while let Some(rest) = relative
            .strip_prefix("./")
            .or_else(|| relative.strip_prefix(".\\"))
        {
            relative = rest;
        }
        safe_relative_path(relative)
            .map_err(|_| invalid("its executable is not a path inside the install folder"))?;
    }
    Ok(())
}

pub(crate) fn check_save_paths(rules: &[SavePathRule]) -> Result<(), LibraryError> {
    for rule in rules {
        let climbs = rule.path.split(['/', '\\']).any(|s| s == "..");
        let bad_store = !rule.store.as_deref().is_none_or(is_platform);
        if rule.path.trim().is_empty() || climbs || bad_store || !rule.include_is_valid() {
            return Err(LibraryError::InvalidSavePath(rule.path.clone()));
        }
    }
    Ok(())
}

/// [`check_save_paths`], and that no rule takes in a shared folder: what a setter and a
/// suggestion are held to. Rules already stored are not checked again.
pub(crate) fn check_new_save_paths(rules: &[SavePathRule]) -> Result<(), LibraryError> {
    check_save_paths(rules)?;
    match rules.iter().find(|rule| too_wide(rule)) {
        Some(wide) => Err(LibraryError::RuleTooWide(wide.path.clone())),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "editing_tests.rs"]
mod tests;
