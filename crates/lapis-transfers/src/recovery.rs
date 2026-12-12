//! Startup: finishes half-done commits, then marks everything else that was active as
//! interrupted. It never starts a provider. Every call blocks.

use chrono::Utc;
use lapis_domain::{GameState, TransferJob, TransferState};
use lapis_store::Store;
use uuid::Uuid;

use crate::commit::{self, Resumed};
use crate::worker::settle;
use crate::{ManagerError, Result};

/// What opening the manager found and did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    pub interrupted: Vec<Uuid>,
    pub committed: Vec<Uuid>,
    /// Commits that could not be finished, and why.
    pub failed: Vec<(Uuid, String)>,
}

pub(crate) fn recover(store: &Store) -> Result<RecoveryReport> {
    let mut report = RecoveryReport::default();
    for mut job in active(store)? {
        if job.pending_commit.is_none() {
            continue;
        }
        let id = job.id;
        match finish(store, &mut job) {
            Ok(Resumed::Completed) => report.committed.push(id),
            Ok(Resumed::Failed(message)) => report.failed.push((id, message)),
            Ok(Resumed::NotSwapped) => {}
            // Settled here so that it isn't interrupted below; the others still run.
            Err(error) => report.failed.push((id, give_up(store, id, &error))),
        }
    }
    report.interrupted = active(store)?.iter().map(|j| j.id).collect();
    store.mark_transfers_interrupted(Utc::now())?;
    Ok(report)
}

/// Settles a commit that could not be taken up as half applied, keeping `pending_commit`.
/// Returns why, adding what stopped even that.
fn give_up(store: &Store, id: Uuid, error: &ManagerError) -> String {
    let settled = store
        .transfer(id)
        .map_err(ManagerError::from)
        .and_then(|stored| match stored.filter(|j| j.state.is_active()) {
            Some(mut job) => commit::half_applied(store, &mut job, error).map(drop),
            None => Ok(()),
        });
    match settled {
        Ok(()) => error.to_string(),
        Err(second) => format!("{error}; not recorded: {second}"),
    }
}

fn active(store: &Store) -> Result<Vec<TransferJob>> {
    let mut jobs = store.transfers(None, u32::MAX)?;
    jobs.retain(|j| j.state.is_active());
    Ok(jobs)
}

fn finish(store: &Store, job: &mut TransferJob) -> Result<Resumed> {
    job.transition_to(TransferState::Running, Utc::now())?;
    let game = job.game_id.map(|id| store.game(id)).transpose()?.flatten();
    let transferring = game
        .filter(|g| g.state.can_become(GameState::Transferring))
        .map(|_| settle(GameState::Transferring, None));
    store.settle_transfer(job, transferring.as_ref())?;
    commit::resume(store, job)
}

#[cfg(test)]
#[path = "recovery_tests.rs"]
pub(crate) mod tests;
