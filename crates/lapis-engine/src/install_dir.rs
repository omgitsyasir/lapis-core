//! Where a game's files are: pointing the record at another folder, or at none, and
//! counting what the folder holds.

use std::fs;
use std::path::{Path, PathBuf};

use lapis_domain::GameEntity;
use lapis_fs::inspect_protection;
use lapis_store::InstallDirChange;
use uuid::Uuid;

use crate::import::install_dir as check_dir;
use crate::library_error::{LibraryError, game_not_found};
use crate::{LapisEngine, Result};

/// The folder a game's overlays keep what they replaced in; not part of the game.
const VANILLA: &str = ".lapis-vanilla";

impl LapisEngine {
    /// Points the game at the folder its files are in, or with `None` says it has none
    /// here. Files are never touched. A folder gives `Installed` if the game has something
    /// to run, else `Staged` and `needsSetup`; `None` gives `Catalog`, or `Available` if a
    /// source remains.
    ///
    /// The folder must be an absolute path to an existing folder that is not a link and
    /// does not overlap the data or staging folders (`game.invalidInstallDir`), or another
    /// game's (`game.installDirTaken`). Refused while the game runs (`game.running`), is
    /// transferring (`transfer.active`), is being uninstalled (`game.busy`) or has its
    /// metadata refreshed (`metadata.busy`).
    pub async fn set_install_dir(&self, id: Uuid, path: Option<PathBuf>) -> Result<GameEntity> {
        let set = path.is_some();
        let game = self
            .blocking(move |inner| {
                if inner.refreshes.is_busy(id) {
                    return Err(LibraryError::MetadataBusy(id).into());
                }
                let change = match path {
                    Some(path) => {
                        let dir = check_dir(&inner.data_dir, &inner.host.home, &path)?;
                        // Outside the transaction: both read the whole folder.
                        let size_bytes = folder_size(&dir);
                        let found = inspect_protection(&dir).map_err(LibraryError::from)?;
                        InstallDirChange::Set {
                            dir,
                            size_bytes,
                            found,
                        }
                    }
                    None => InstallDirChange::Clear,
                };
                let game = inner.store.set_install_dir(id, change)?;
                inner.changed(id);
                Ok(inner.viewed(game))
            })
            .await?;
        if set {
            self.auto_process(id);
        }
        Ok(game)
    }

    /// Counts the bytes of the game's folder again, leaving out its `.lapis-vanilla/`, and
    /// stores them. The game must be installed here (`game.notInstalled`).
    pub async fn recalculate_install_size(&self, id: Uuid) -> Result<u64> {
        self.blocking(move |inner| {
            let game = inner.store.game(id)?.ok_or_else(|| game_not_found(id))?;
            let here = game.is_installed_here();
            let dir = game.install_dir.filter(|d| here && d.is_dir());
            let dir = dir.ok_or(LibraryError::NotInstalledHere(id))?;
            let size = folder_size(&dir);
            inner.store.edit_game(id, move |game| {
                game.install_size_bytes = Some(size);
                Ok(())
            })?;
            inner.changed(id);
            Ok(size)
        })
        .await
    }
}

/// The bytes of the files under `root`, links not followed and `root`'s own
/// `.lapis-vanilla/` left out. What can't be read is left out.
pub(crate) fn folder_size(root: &Path) -> u64 {
    let mut total = 0;
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let leave = dir == root && entry.file_name() == VANILLA;
            match entry.metadata() {
                Ok(metadata) if metadata.is_dir() && !leave => pending.push(entry.path()),
                Ok(metadata) if metadata.is_file() => total += metadata.len(),
                _ => {}
            }
        }
    }
    total
}

#[cfg(test)]
#[path = "install_dir_tests.rs"]
mod tests;
