//! Dropping a transfer's files, and guarding what one may still need to roll back.

use std::fs;
use std::path::Path;

use lapis_domain::{CanonicalId, TransferJob};
use lapis_store::Store;
use uuid::Uuid;

use crate::commit::{Disk, Folders};
use crate::error::at;
use crate::worker::revert;
use crate::{ManagerError, Result, paths};

/// Another transfer must not write where a half-applied one may still roll back, nor touch
/// its game, whose state the rollback restores.
pub(crate) fn refuse_half_applied(
    store: &Store,
    destination: &Path,
    game: Option<&CanonicalId>,
    except: Option<Uuid>,
) -> Result<()> {
    let jobs = store.transfers(None, u32::MAX)?;
    let half = jobs.iter().find(|j| {
        Some(j.id) != except
            && !j.state.is_active()
            && j.pending_commit.is_some()
            && (paths::same_dir(&Folders::of(j).destination, destination)
                || game.is_some() && j.canonical_id.as_ref() == game)
    });
    match half {
        Some(job) => Err(ManagerError::HalfApplied(job.id)),
        None => Ok(()),
    }
}

/// Undoes a half-applied swap, deletes staging and drops the job. Never deletes the
/// destination folder's install.
pub(crate) fn discard_files(store: &Store, mut job: TransferJob) -> Result<()> {
    let folders = Folders::of(&job);
    if let Some(pending) = job.pending_commit.clone() {
        let disk = folders.inspect()?;
        let retired = folders.retired.is_dir();
        // Without the old install to put back, the new files are all there is.
        if disk == Disk::Swapped && (retired || !pending.replaces_existing) {
            rename(&folders.destination, &folders.staging)?;
        }
        if disk != Disk::NotSwapped && retired {
            if folders.destination.is_dir() && !paths::is_non_empty(&folders.destination)? {
                fs::remove_dir(&folders.destination).map_err(at(&folders.destination))?;
            }
            rename(&folders.retired, &folders.destination)?;
        }
        job.pending_commit = None;
        store.settle_transfer(&job, Some(&revert(&job)))?;
    }
    let staged = fs::symlink_metadata(&folders.staging).is_ok_and(|m| m.is_dir());
    if job.destination.is_some() && staged {
        fs::remove_dir_all(&folders.staging).map_err(at(&folders.staging))?;
    }
    store.discard_transfer(job.id)?;
    Ok(())
}

fn rename(from: &Path, to: &Path) -> Result<()> {
    fs::rename(from, to).map_err(at(from))
}

#[cfg(test)]
#[path = "half_applied_tests.rs"]
mod tests;
