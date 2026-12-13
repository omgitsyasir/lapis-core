//! Checking what arrived, in staging. Nothing here touches the existing install.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lapis_domain::{
    LaunchAction, ProtectionInfo, TransferError, TransferJob, TransferState, TreeHash,
};
use lapis_fs::{FsError, hash_tree, inspect_protection, restore_exec_bits, safe_relative_path};
use tokio::sync::watch;

use crate::delivery_check::check_actions;
use crate::registry::{Handle, Signal};
use crate::worker::{Engine, fail, failure, stop};
use crate::{Result, paths};

const VANILLA: &str = ".lapis-vanilla";

/// Files that passed every check.
#[derive(Debug, Clone)]
pub(crate) struct Verified {
    pub tree_hash: TreeHash,
    pub install_size_bytes: u64,
    pub protection: ProtectionInfo,
}

#[derive(Debug)]
struct Rejected {
    error: TransferError,
    download_again: bool,
}

/// `None` when the job has been settled instead.
pub(crate) async fn run(
    engine: &Engine,
    handle: &Handle<'_>,
    job: &mut TransferJob,
) -> Result<Option<Verified>> {
    let destination = PathBuf::from(job.destination.clone().unwrap_or_default());
    let staging = paths::staging_dir(&destination, job.id);
    // Progress on this step means these files passed the first check before, so any
    // `.lapis-vanilla/` in them now is the one this manager wrote.
    let checked_before = job.steps.get(1).is_some_and(|s| s.progress.is_some());
    set_step(job, checked_before.then_some(0.0));
    engine.save(job, None).await?;

    let folder = staging.clone();
    let delivered: Vec<LaunchAction> = job
        .delivered
        .iter()
        .flat_map(|d| d.actions.clone())
        .collect();
    let checked = tokio::task::spawn_blocking(move || {
        check_staging(&folder, checked_before)?;
        check_actions(&folder, &delivered)
            .map_err(|message| rejected("delivery.invalidAction", message, false))
    })
    .await?;
    if let Err(rejected) = checked {
        return reject(engine, handle, job, rejected).await;
    }
    set_step(job, Some(0.0));
    engine.save(job, None).await?;

    let game_id = job.game_id;
    let existing = engine
        .blocking(move |store| Ok(game_id.map(|id| store.game(id)).transpose()?.flatten()))
        .await?;
    let actions = existing.iter().flat_map(|g| &g.actions);
    let delivered = job.delivered.iter().flat_map(|d| &d.actions);
    let executables = executables(actions.chain(delivered));
    let expected = job.expected_tree_hash.clone();
    let signal = handle.signal.clone();
    let verified = tokio::task::spawn_blocking(move || {
        verify(&staging, expected.as_ref(), &executables, &signal)
    })
    .await?;

    match verified {
        Ok(Some(verified)) => Ok(Some(verified)),
        Ok(None) => {
            let signal = *handle.signal.borrow();
            stop(engine, handle, job, signal).await?;
            Ok(None)
        }
        Err(rejected) => reject(engine, handle, job, rejected).await,
    }
}

async fn reject(
    engine: &Engine,
    handle: &Handle<'_>,
    job: &mut TransferJob,
    rejected: Rejected,
) -> Result<Option<Verified>> {
    fail(engine, handle, job, rejected.error, rejected.download_again).await?;
    Ok(None)
}

fn set_step(job: &mut TransferJob, progress: Option<f64>) {
    if let Some(step) = job.steps.get_mut(1) {
        step.state = TransferState::Running;
        step.progress = progress;
    }
}

fn rejected(code: &str, message: impl ToString, retryable: bool) -> Rejected {
    Rejected {
        error: failure(code, message, retryable),
        download_again: false,
    }
}

fn io_failed(error: io::Error) -> Rejected {
    rejected("finalize.io", error, true)
}

fn fs_failed(error: FsError) -> Rejected {
    let unhashable = matches!(
        error,
        FsError::Symlink(_)
            | FsError::CaseCollision { .. }
            | FsError::NotRegularFile(_)
            | FsError::NonUtf8Name(_)
            | FsError::ForbiddenName(_)
    );
    if unhashable {
        rejected("tree.unhashable", error, false)
    } else {
        rejected("finalize.io", error, true)
    }
}

/// Must pass before hashing, which trusts the overlay manifests it finds.
fn check_staging(staging: &Path, checked_before: bool) -> std::result::Result<(), Rejected> {
    let mut files = 0;
    for entry in fs::read_dir(staging).map_err(io_failed)? {
        let entry = entry.map_err(io_failed)?;
        let reserved = entry.file_name().eq_ignore_ascii_case(VANILLA);
        if !reserved {
            files += 1;
        } else if checked_before && entry.file_type().map_err(io_failed)?.is_dir() {
            fs::remove_dir_all(entry.path()).map_err(io_failed)?;
        } else {
            let message = "the delivery holds a '.lapis-vanilla' of its own";
            return Err(rejected("staging.reserved", message, false));
        }
    }
    if files == 0 {
        let mut empty = rejected("staging.empty", "nothing arrived", true);
        empty.download_again = true;
        return Err(empty);
    }
    Ok(())
}

/// `None` when asked to stop between stages.
fn verify(
    staging: &Path,
    expected: Option<&TreeHash>,
    executables: &[String],
    signal: &watch::Receiver<Signal>,
) -> std::result::Result<Option<Verified>, Rejected> {
    let stopped = || *signal.borrow() != Signal::None;
    if stopped() {
        return Ok(None);
    }
    let manifest = hash_tree(staging).map_err(fs_failed)?;
    if let Some(expected) = expected
        && *expected != manifest.root
    {
        let message = format!("expected {expected}, got {}", manifest.root);
        let mut mismatch = rejected("tree.mismatch", message, true);
        mismatch.download_again = true;
        return Err(mismatch);
    }
    if stopped() {
        return Ok(None);
    }
    let protection = inspect_protection(staging).map_err(fs_failed)?;
    if stopped() {
        return Ok(None);
    }
    restore_exec_bits(staging, executables).map_err(fs_failed)?;
    lapis_fs::save_tree_manifest(staging, &manifest).map_err(fs_failed)?;
    if stopped() {
        return Ok(None);
    }
    Ok(Some(Verified {
        tree_hash: manifest.root,
        install_size_bytes: manifest.files.iter().map(|f| f.size).sum(),
        protection,
    }))
}

/// The actions' executables that are inside the install.
fn executables<'a>(actions: impl Iterator<Item = &'a LaunchAction>) -> Vec<String> {
    actions
        .filter_map(|a| safe_relative_path(&a.executable).ok())
        .collect()
}

#[cfg(test)]
#[path = "finalize_tests.rs"]
mod tests;
