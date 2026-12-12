//! Adding a game whose files are already on this computer.

use std::fs;
use std::path::{Component, Path, PathBuf};

use lapis_domain::{CanonicalId, GameEntity, GameSource, GameSourceKind, GameState, InstallOrigin};
use lapis_fs::inspect_protection;
use lapis_store::{NEEDS_ACTION, StoreError};
use uuid::Uuid;

use crate::editing::{check_actions, check_save_paths};
use crate::engine::Inner;
use crate::error::LibraryError;
use crate::{LapisEngine, LocalGameDto, Result};

/// The driver of a source that is a folder the user picked.
const DRIVER: &str = "manual";

impl LapisEngine {
    /// Adds the game in `install_dir` without touching the folder. A record of the same
    /// canonical id with no install takes it over. Transfers never write over it.
    pub async fn add_local_game(&self, game: LocalGameDto) -> Result<GameEntity> {
        self.blocking(move |inner| {
            let entity = entity(inner, game)?;
            let id = inner.store.adopt_game(&entity)?;
            inner.changed(id);
            let stored = inner.store.game(id)?.ok_or_else(|| StoreError::NotFound {
                entity: "game",
                id: id.to_string(),
            })?;
            Ok(inner.viewed(stored))
        })
        .await
    }
}

/// The record for `game`, after checking its folder.
fn entity(inner: &Inner, game: LocalGameDto) -> Result<GameEntity> {
    check_actions(&game.actions)?;
    check_save_paths(&game.save_paths)?;
    let dir = install_dir(&inner.data_dir, &inner.host.home, &game.install_dir)?;
    let canonical_id = match game.canonical_id {
        Some(id) => id,
        None => {
            CanonicalId::parse(&format!("local:{}", Uuid::new_v4())).map_err(StoreError::from)?
        }
    };

    let mut entity = GameEntity::new(canonical_id, game.title);
    let found = inspect_protection(&dir).map_err(LibraryError::from)?;
    entity.metadata = game.metadata;
    entity.metadata.protection = entity.metadata.protection.merge(&found);
    entity.actions = game.actions;
    entity.roms = game.roms;
    entity.save_paths = game.save_paths;
    entity.sources = vec![GameSource::new(
        GameSourceKind::Local,
        DRIVER,
        dir.to_string_lossy(),
    )];
    entity.install_size_bytes = Some(folder_size(&dir));
    entity.install_dir = Some(dir);
    entity.install_origin = InstallOrigin::Adopted;

    let runnable = !entity.actions.is_empty() || !entity.roms.is_empty();
    entity
        .transition_to(if runnable {
            GameState::Installed
        } else {
            GameState::Staged
        })
        .map_err(StoreError::from)?;
    entity.state_detail = (!runnable).then(|| NEEDS_ACTION.to_owned());
    Ok(entity)
}

/// `path` as it will be recorded, if a game may live there.
fn install_dir(data_dir: &Path, home: &Path, path: &Path) -> Result<PathBuf, LibraryError> {
    let invalid = |reason| LibraryError::InvalidInstallDir {
        path: path.to_path_buf(),
        reason,
    };
    if !path.is_absolute() {
        return Err(invalid("it is not an absolute path"));
    }
    if path.to_str().is_none() {
        return Err(invalid("its name is not valid UTF-8"));
    }
    if path.components().any(|c| c == Component::ParentDir) {
        return Err(invalid("it contains '..'"));
    }
    // Without a trailing separator, which would follow a link.
    let dir: PathBuf = path.components().collect();
    let metadata = fs::symlink_metadata(&dir).map_err(|_| invalid("there is no such folder"))?;
    if !metadata.is_dir() {
        return Err(invalid("it is not a folder, or is a link"));
    }

    let real = fs::canonicalize(&dir).map_err(|_| invalid("it can't be resolved"))?;
    if real.parent().is_none() {
        return Err(invalid("it is a whole drive"));
    }
    let real_home = fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    if real_home.starts_with(&real) || home.starts_with(&dir) {
        return Err(invalid("it holds the home folder"));
    }
    let staging = |part: Component<'_>| {
        let name = part.as_os_str();
        name.eq_ignore_ascii_case(".lapis-staging")
    };
    if dir.components().any(staging) || real.components().any(staging) {
        return Err(invalid("it is inside a transfer's staging folder"));
    }
    let data = fs::canonicalize(data_dir).map_err(|_| invalid("the data folder can't be read"))?;
    if real.starts_with(&data) || data.starts_with(&real) {
        return Err(invalid("it overlaps the engine's data folder"));
    }
    Ok(dir)
}

/// The bytes of the files under `root`, links not followed. What can't be read is left out.
fn folder_size(root: &Path) -> u64 {
    let mut total = 0;
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            match entry.metadata() {
                Ok(metadata) if metadata.is_dir() => pending.push(entry.path()),
                Ok(metadata) if metadata.is_file() => total += metadata.len(),
                _ => {}
            }
        }
    }
    total
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;
