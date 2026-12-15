//! `takeSnapshot`: a save flush now, whose save is marked as taken by hand.

use std::sync::{Arc, Weak};

use lapis_rpc::Token;
use tokio::time::Instant;
use uuid::Uuid;

use crate::LapisEngine;
use crate::engine::Inner;
use crate::ipc_flush::flush_when_due;
use crate::ipc_runs::{Owned, Runs, Snapshot, of};

/// The reason a snapshot's save gets, unless it has one.
pub(crate) const MANUAL: &str = "manual";

impl Runs {
    /// Makes the run's flush due now and has it mark its save. A later snapshot before the
    /// flush replaces the label.
    pub(crate) fn request_snapshot(
        self: &Arc<Self>,
        inner: &Weak<Inner>,
        game_id: Uuid,
        token: &Token,
        label: Option<String>,
    ) {
        let mut games = self.games();
        let run = of(&mut games, game_id, token);
        let now = Instant::now();
        let first = run.flush_due.map_or(now, |(first, _)| first);
        run.flush_due = Some((first, now));
        run.snapshot = Some(Snapshot {
            label: label.filter(|label| !label.is_empty()),
        });
        match run.flush_task {
            Some(_) => run.flush_wake.notify_one(),
            None => {
                let flushing =
                    flush_when_due(Arc::clone(self), inner.clone(), game_id, token.clone());
                run.flush_task = Some(Owned(tokio::spawn(flushing)));
            }
        }
    }
}

/// Gives the save `save_id`, or the latest one when it is `None`, the reason
/// [`MANUAL`] unless it has a reason, and the snapshot's label when there is one. What can't be
/// marked now stays as it is.
pub(crate) async fn mark(
    inner: &Arc<Inner>,
    game_id: Uuid,
    save_id: Option<String>,
    snapshot: Snapshot,
) {
    let engine = LapisEngine::of(Arc::clone(inner));
    let marked = engine.blocking(move |inner| {
        let entry = match save_id {
            Some(save_id) => inner.store.save_entry(game_id, &save_id)?,
            None => inner.store.save_head(game_id)?,
        };
        let Some(entry) = entry else {
            return Ok(());
        };
        if entry.reason.is_none() {
            inner
                .store
                .set_save_reason(game_id, &entry.save_id, Some(MANUAL))?;
        }
        if let Some(label) = snapshot.label {
            inner
                .store
                .set_save_label(game_id, &entry.save_id, Some(&label))?;
        }
        Ok(())
    });
    // The save itself is recorded; only its marks are missing.
    let _ = marked.await;
}

#[cfg(test)]
#[path = "ipc_snapshot_tests.rs"]
mod tests;
