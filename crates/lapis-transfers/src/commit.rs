//! Swapping verified files into the destination. Not cancellable, and every call blocks.
//! Once the new files are in place the job only rolls forward.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use lapis_domain::{GameEntity, GameState, PendingCommit, TransferJob, TransferState};
use lapis_store::{GameSettle, InstallCommit, Store};
use uuid::Uuid;

use crate::finalize::Verified;
use crate::worker::{failure, revert, settle};
use crate::{Result, carry_over, paths};

pub(crate) const HALF_APPLIED: &str = "update half-applied; resume the transfer";

/// What became of a commit that was found unfinished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Resumed {
    /// Nothing was swapped; `pending_commit` is cleared and the job starts over.
    NotSwapped,
    Completed,
    /// The job is settled as failed, with this message.
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Disk {
    Swapped,
    /// The old install is retired but the new one isn't in place.
    HalfSwapped,
    NotSwapped,
    Unfinishable,
}

#[derive(Debug)]
pub(crate) struct Folders {
    pub destination: PathBuf,
    pub staging: PathBuf,
    pub retired: PathBuf,
}

impl Folders {
    pub fn of(job: &TransferJob) -> Self {
        let destination = PathBuf::from(job.destination.clone().unwrap_or_default());
        Self {
            staging: paths::staging_dir(&destination, job.id),
            retired: paths::retired_dir(&destination, job.id),
            destination,
        }
    }

    /// How far a commit got, judging by what is on disk.
    pub fn inspect(&self) -> Result<Disk> {
        let staging = self.staging.is_dir();
        let retired = self.retired.is_dir();
        let destination = self.destination.is_dir();
        Ok(match (staging, retired, destination) {
            (false, _, true) => Disk::Swapped,
            (true, false, _) => Disk::NotSwapped,
            (true, true, false) => Disk::HalfSwapped,
            (true, true, true) if !paths::is_non_empty(&self.destination)? => Disk::HalfSwapped,
            _ => Disk::Unfinishable,
        })
    }
}

/// Commits a running job. On return `job` is `Completed` or `Failed`, and persisted.
pub(crate) fn run(store: &Store, job: &mut TransferJob, verified: Verified) -> Result<()> {
    let folders = Folders::of(job);
    let game = game_of(store, job)?;
    let install_dir = game.as_ref().and_then(|g| g.install_dir.as_deref());
    if let Err(error) = paths::check_replaceable(&folders.destination, install_dir) {
        return abandon(store, job, "destination.occupied", error, false);
    }
    let replaces_existing = paths::is_non_empty(&folders.destination)?;
    job.pending_commit = Some(PendingCommit {
        tree_hash: verified.tree_hash,
        install_size_bytes: verified.install_size_bytes,
        protection: verified.protection,
        replaces_existing,
    });
    store.settle_transfer(job, None)?;

    if replaces_existing {
        if let Err(error) = lapis_fs::strip_all(&folders.destination) {
            return abandon(store, job, "overlay.strip_incomplete", error, false);
        }
        if let Err(error) = fs::rename(&folders.destination, &folders.retired) {
            return abandon(store, job, "install.busy", error, true);
        }
    } else if folders.destination.exists()
        && let Err(error) = fs::remove_dir(&folders.destination)
    {
        return abandon(store, job, "install.busy", error, false);
    }

    if let Err(error) = fs::rename(&folders.staging, &folders.destination) {
        if replaces_existing && fs::rename(&folders.retired, &folders.destination).is_err() {
            half_applied(store, job, &error)?;
            return Ok(());
        }
        return abandon(store, job, "install.busy", error, replaces_existing);
    }
    finish(store, job, &folders)?;
    Ok(())
}

/// Takes up a commit that was interrupted or failed part way.
pub(crate) fn resume(store: &Store, job: &mut TransferJob) -> Result<Resumed> {
    let folders = Folders::of(job);
    match folders.inspect()? {
        Disk::Swapped => finish(store, job, &folders),
        Disk::HalfSwapped => {
            if folders.destination.exists() {
                // Empty, or `inspect` would not have called this half swapped.
                if let Err(error) = fs::remove_dir(&folders.destination) {
                    return half_applied(store, job, &error);
                }
            }
            match fs::rename(&folders.staging, &folders.destination) {
                Ok(()) => finish(store, job, &folders),
                Err(error) => half_applied(store, job, &error),
            }
        }
        Disk::NotSwapped => {
            let pending = job.pending_commit.take();
            let replaced = pending.is_some_and(|p| p.replaces_existing);
            let stripped = replaced && !has_overlay(&folders.destination);
            let game = game_of(store, job)?.filter(|_| stripped);
            let cleared = game.map(|g| GameSettle {
                state: g.state,
                detail: g.state_detail,
                clear_overlay: true,
            });
            store.settle_transfer(job, cleared.as_ref())?;
            Ok(Resumed::NotSwapped)
        }
        Disk::Unfinishable => half_applied(store, job, &"the new files are missing"),
    }
}

/// Clears the commit of a stopped job that never swapped anything, so that it resumes like
/// any other job and can be stopped again. The game goes back to where it was.
pub(crate) fn release_unswapped(store: &Store, id: Uuid) -> Result<()> {
    let Some(mut job) = store.transfer(id)? else {
        return Ok(());
    };
    let stuck = !job.state.is_active() && job.pending_commit.is_some();
    if stuck && Folders::of(&job).inspect()? == Disk::NotSwapped {
        resume(store, &mut job)?;
        store.settle_transfer(&job, Some(&revert(&job)))?;
    }
    Ok(())
}

/// Carries the player's files over, records the install and drops the old one.
fn finish(store: &Store, job: &mut TransferJob, folders: &Folders) -> Result<Resumed> {
    match record(store, job, folders) {
        Ok(keep_retired) => {
            if !keep_retired
                && folders.retired.exists()
                && let Err(error) = fs::remove_dir_all(&folders.retired)
            {
                let left = folders.retired.display();
                job.log_tail.push(format!("left behind {left}: {error}"));
                store.settle_transfer(job, None)?;
            }
            Ok(Resumed::Completed)
        }
        Err(error) => half_applied(store, job, &error),
    }
}

/// Returns whether the retired folder still holds something that couldn't be carried.
fn record(store: &Store, job: &mut TransferJob, folders: &Folders) -> Result<bool> {
    let Some(pending) = job.pending_commit.clone() else {
        return Ok(false);
    };
    let game = game_of(store, job)?;
    let delivered = job.delivered.clone().unwrap_or_default();
    let mut done = job.clone();
    let mut keep_retired = false;
    if folders.retired.is_dir() {
        let prefixes = match game.as_ref() {
            Some(g) => {
                let identities = carry_over::identities(store, g, &delivered.save_paths)?;
                carry_over::mutable_prefixes(g, &delivered.save_paths, &identities)
            }
            None => Vec::new(),
        };
        let warnings = carry_over::run(&folders.retired, &folders.destination, job.id, &prefixes)?;
        keep_retired = !warnings.is_empty();
        done.log_tail.extend(warnings);
    }

    done.transition_to(TransferState::Completed, Utc::now())?;
    done.pending_commit = None;
    done.error = None;
    done.bytes_per_second = None;
    for step in &mut done.steps {
        step.state = TransferState::Completed;
        step.progress = Some(1.0);
    }
    let install = InstallCommit {
        install_dir: folders.destination.clone(),
        install_size_bytes: pending.install_size_bytes,
        tree_hash: pending.tree_hash,
        protection: pending.protection,
        delivered,
    };
    store.commit_install(&done, &install)?;
    *job = done;
    Ok(keep_retired)
}

/// Gives up before the swap: the old install, if any, is where it was.
fn abandon(
    store: &Store,
    job: &mut TransferJob,
    code: &str,
    error: impl ToString,
    overlay_stripped: bool,
) -> Result<()> {
    job.pending_commit = None;
    job.error = Some(failure(code, error, true));
    job.transition_to(TransferState::Failed, Utc::now())?;
    let game = GameSettle {
        clear_overlay: overlay_stripped,
        ..revert(job)
    };
    store.settle_transfer(job, Some(&game))?;
    Ok(())
}

/// Fails the job but keeps `pending_commit`, so a resume finishes the swap.
pub(crate) fn half_applied(
    store: &Store,
    job: &mut TransferJob,
    error: &dyn ToString,
) -> Result<Resumed> {
    let message = error.to_string();
    let mut failed = failure("commit.half_applied", &message, true);
    failed.action = Some("resume the transfer".to_owned());
    job.error = Some(failed);
    job.transition_to(TransferState::Failed, Utc::now())?;
    let stripped = job
        .pending_commit
        .as_ref()
        .is_some_and(|p| p.replaces_existing);
    let game = GameSettle {
        clear_overlay: stripped,
        ..settle(GameState::Broken, Some(HALF_APPLIED))
    };
    store.settle_transfer(job, Some(&game))?;
    Ok(Resumed::Failed(message))
}

fn game_of(store: &Store, job: &TransferJob) -> Result<Option<GameEntity>> {
    Ok(job.game_id.map(|id| store.game(id)).transpose()?.flatten())
}

/// Whether any overlay is still recorded in the install.
fn has_overlay(root: &Path) -> bool {
    fs::read_dir(root.join(".lapis-vanilla")).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("overlay-"))
    })
}

#[cfg(test)]
#[path = "commit_tests.rs"]
mod tests;
