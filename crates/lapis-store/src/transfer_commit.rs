//! The last write of an install: the job completes and the game gets its files together.

use std::path::PathBuf;

use lapis_domain::{
    DeliveredContent, GameState, InstallOrigin, OverlayState, ProtectionInfo, TransferJob,
    TransferState, TreeHash,
};

use crate::games::{game_in, upsert_game_in};
use crate::transfer_queue::job_in;
use crate::transfer_settle::wrong_state;
use crate::transfers::write_job;
use crate::{Result, Store, StoreError};

/// Why an installed game with neither actions nor ROMs is `Staged`.
pub const NEEDS_ACTION: &str = "needs a launch action";

/// The files now in place.
#[derive(Debug, Clone, PartialEq)]
pub struct InstallCommit {
    pub install_dir: PathBuf,
    pub install_size_bytes: u64,
    pub tree_hash: TreeHash,
    /// Found in the files.
    pub protection: ProtectionInfo,
    pub delivered: DeliveredContent,
}

impl Store {
    /// Completes a running job (`job.state` must be `Completed`) and records the install on
    /// its game, returning the game's new state. Delivered content only fills empty lists.
    pub fn commit_install(&self, job: &TransferJob, install: &InstallCommit) -> Result<GameState> {
        self.write(|tx| {
            let stored =
                job_in(tx, job.id)?.ok_or_else(|| StoreError::not_found("transfer", job.id))?;
            if stored.state != TransferState::Running || job.state != TransferState::Completed {
                return Err(wrong_state(stored.state, job.state));
            }
            let game_id = stored
                .game_id
                .ok_or_else(|| StoreError::not_found("game of transfer", job.id))?;
            let mut game = game_in(tx, "WHERE id = ?1", &game_id.to_string())?
                .ok_or_else(|| StoreError::not_found("game", game_id))?;

            game.install_dir = Some(install.install_dir.clone());
            game.install_origin = InstallOrigin::Transfer;
            game.install_size_bytes = Some(install.install_size_bytes);
            let tree_hash = install.tree_hash.to_string();
            // A build nobody named is unknown once the files change.
            if let Some(version) = &install.delivered.version {
                game.version = Some(version.clone());
            } else if game.tree_hash.as_ref() != Some(&tree_hash) {
                game.version = None;
            }
            let installed = game.version.as_ref().and_then(|v| v.build_id.as_ref());
            let offered = game.available_version.as_ref();
            if installed.is_some() && installed == offered.and_then(|v| v.build_id.as_ref()) {
                game.available_version = None;
            }
            game.tree_hash = Some(tree_hash);
            game.metadata.protection = game.metadata.protection.merge(&install.protection);
            if game.actions.is_empty() {
                game.actions.clone_from(&install.delivered.actions);
            }
            if game.roms.is_empty() {
                game.roms.clone_from(&install.delivered.roms);
            }
            if game.save_paths.is_empty() {
                game.save_paths.clone_from(&install.delivered.save_paths);
            }
            game.overlay = OverlayState::default();

            let state = if game.actions.is_empty() && game.roms.is_empty() {
                GameState::Staged
            } else {
                GameState::Installed
            };
            game.transition_to(state)?;
            game.state_detail = (state == GameState::Staged).then(|| NEEDS_ACTION.to_owned());
            upsert_game_in(tx, &game)?;

            let mut job = job.clone();
            job.game_id = Some(game_id);
            job.pending_commit = None;
            write_job(tx, &job)?;
            Ok(state)
        })
    }
}

#[cfg(test)]
#[path = "transfer_commit_tests.rs"]
mod tests;
