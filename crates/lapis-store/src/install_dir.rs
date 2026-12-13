//! Pointing a record at another install folder, or at none. Files are never touched.

use std::path::{Path, PathBuf};

use lapis_domain::{
    GameEntity, GameSourceKind, GameState, InstallOrigin, OverlayState, ProtectionInfo,
};
use uuid::Uuid;

use crate::editing::{check_install_dir, settle_installed};
use crate::games::{game_in, upsert_game_in};
use crate::transfers::{SELECT, read_job};
use crate::uninstall::not_busy;
use crate::{Result, Store, StoreError};

/// What [`Store::set_install_dir`] does to the record.
#[derive(Debug, Clone)]
pub enum InstallDirChange {
    /// The game's files are in `dir`.
    Set {
        dir: PathBuf,
        size_bytes: u64,
        /// The DRM and anti-cheat found in the folder.
        found: ProtectionInfo,
    },
    /// The game has no install here any more.
    Clear,
}

impl Store {
    /// Changes where the game is installed, in one write transaction. Refused while the
    /// game runs, is transferring, has an active job or is being uninstalled, and for a
    /// folder that is, holds or lies in another game's.
    pub fn set_install_dir(&self, id: Uuid, change: InstallDirChange) -> Result<GameEntity> {
        self.write_resolving(|tx, paths| {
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
            let old = game
                .install_dir
                .take()
                .filter(|d| !d.as_os_str().is_empty());
            match &change {
                InstallDirChange::Set {
                    dir,
                    size_bytes,
                    found,
                } => {
                    game.install_dir = Some(dir.clone());
                    check_install_dir(tx, &game, paths)?;
                    if old.is_none() {
                        game.install_origin = InstallOrigin::Adopted;
                    }
                    game.install_size_bytes = Some(*size_bytes);
                    game.tree_hash = None;
                    game.metadata.protection = game.metadata.protection.merge(found);
                    relocate_local(&mut game, old.as_deref(), dir);
                    settle_installed(&mut game)?;
                }
                InstallDirChange::Clear => {
                    game.install_size_bytes = None;
                    game.tree_hash = None;
                    game.overlay = OverlayState::default();
                    if let Some(old) = &old {
                        let old = old.to_string_lossy();
                        game.sources.retain(|s| {
                            !(s.kind == GameSourceKind::Local && same_path(&s.external_key, &old))
                        });
                    }
                    let to = if game.sources.is_empty() {
                        GameState::Catalog
                    } else {
                        GameState::Available
                    };
                    game.transition_to(to)?;
                    game.state_detail = None;
                }
            }
            upsert_game_in(tx, &game)?;
            game_in(tx, "WHERE id = ?1", &key)?.ok_or_else(|| StoreError::not_found("game", id))
        })
    }
}

fn same_path(a: &str, b: &str) -> bool {
    a.trim_end_matches(['/', '\\']) == b.trim_end_matches(['/', '\\'])
}

/// Points the `Local` source of the old folder at the new one.
fn relocate_local(game: &mut GameEntity, old: Option<&Path>, new: &Path) {
    let Some(old) = old else { return };
    let old = old.to_string_lossy();
    for source in &mut game.sources {
        if source.kind == GameSourceKind::Local && same_path(&source.external_key, &old) {
            source.external_key = new.to_string_lossy().into_owned();
        }
    }
}

#[cfg(test)]
#[path = "install_dir_tests.rs"]
mod tests;
