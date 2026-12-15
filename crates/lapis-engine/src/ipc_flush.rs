//! A run's save flushes: a burst of `saveFlush` requests becomes one snapshot, retried while
//! the game is still writing. A `takeSnapshot` asks for one now.

use std::io;
use std::sync::{Arc, Weak};
use std::time::Duration;

use lapis_domain::{DiagnosticLevel, DiagnosticSource};
use lapis_launch::{FlushOutcome, FlushSkip, LaunchError};
use lapis_rpc::Token;
use lapis_rpc::types::{FLUSH_FAILED, FLUSH_SKIPPED};
use lapis_saves::SavesError;
use tokio::time::{Instant, sleep, sleep_until};
use uuid::Uuid;

use crate::EngineError;
use crate::diagnostics::entry;
use crate::engine::Inner;
use crate::ipc_runs::{Owned, Runs, Snapshot, current, of};
use crate::ipc_snapshot::mark;

/// A burst of flush requests is waited out for at most this many delays.
const FLUSH_CAP: u32 = 5;
const FLUSH_RETRIES: u32 = 3;
const RETRY_AFTER: Duration = Duration::from_secs(1);

impl Runs {
    /// Starts or pushes back the run's flush.
    pub(crate) fn request_flush(
        self: &Arc<Self>,
        inner: &Weak<Inner>,
        game_id: Uuid,
        token: &Token,
    ) {
        let mut games = self.games();
        let run = of(&mut games, game_id, token);
        let now = Instant::now();
        let first = run.flush_due.map_or(now, |(first, _)| first);
        let cap = first + self.flush_delay * FLUSH_CAP;
        run.flush_due = Some((first, (now + self.flush_delay).min(cap)));
        if run.flush_task.is_none() {
            let flushing = flush_when_due(Arc::clone(self), inner.clone(), game_id, token.clone());
            run.flush_task = Some(Owned(tokio::spawn(flushing)));
        }
    }

    /// True the first time for the run.
    fn note_skip(&self, game_id: Uuid, token: &Token) -> bool {
        let mut games = self.games();
        let run = current(&mut games, game_id, token);
        run.is_some_and(|run| !std::mem::replace(&mut run.skip_noted, true))
    }
}

/// Flushes each burst once it has settled, one at a time, and ends when none is waiting.
pub(crate) async fn flush_when_due(
    runs: Arc<Runs>,
    inner: Weak<Inner>,
    game_id: Uuid,
    token: Token,
) {
    loop {
        let due = {
            let mut games = runs.games();
            let Some(run) = current(&mut games, game_id, &token) else {
                return;
            };
            match run.flush_due {
                None => {
                    run.flush_task = None;
                    return;
                }
                Some((_, due)) if Instant::now() >= due => {
                    run.flush_due = None;
                    Err(run.snapshot.take())
                }
                Some((_, due)) => Ok((due, Arc::clone(&run.flush_wake))),
            }
        };
        match due {
            Ok((due, wake)) => {
                tokio::select! {
                    () = sleep_until(due) => {}
                    () = wake.notified() => {}
                }
            }
            Err(snapshot) => flush(&runs, &inner, game_id, &token, snapshot).await,
        }
    }
}

/// Whether trying again may help: the game was still writing, or the disk said no.
fn passing(error: &LaunchError) -> bool {
    matches!(
        error,
        LaunchError::Saves(SavesError::SaveChanged(_) | SavesError::Io { .. } | SavesError::Fs(_))
            | LaunchError::Io(io::Error { .. })
            | LaunchError::Fs(_)
    )
}

/// A snapshot asked for marks the save the flush comes to, whether new or the latest.
async fn flush(
    runs: &Runs,
    inner: &Weak<Inner>,
    game_id: Uuid,
    token: &Token,
    snapshot: Option<Snapshot>,
) {
    let mut tries = 0;
    loop {
        let Some(inner) = inner.upgrade() else {
            return;
        };
        match inner.launcher.flush_saves(game_id).await {
            Ok(FlushOutcome::Saved(save_id)) => {
                if let Some(snapshot) = snapshot {
                    mark(&inner, game_id, Some(save_id), snapshot).await;
                }
                return inner.changed(game_id);
            }
            Ok(FlushOutcome::Unchanged) => {
                if let Some(snapshot) = snapshot {
                    mark(&inner, game_id, None, snapshot).await;
                    inner.changed(game_id);
                }
                return;
            }
            Ok(FlushOutcome::Skipped(FlushSkip::NotRunning)) => return,
            Ok(FlushOutcome::Skipped(reason)) => {
                if runs.note_skip(game_id, token) {
                    let message = format!("the saves were not recorded during the run: {reason:?}");
                    note(&inner, game_id, FLUSH_SKIPPED, message).await;
                }
                return;
            }
            Err(LaunchError::ShuttingDown) => return,
            Err(error) if passing(&error) && tries < FLUSH_RETRIES => tries += 1,
            Err(error) => {
                let message = EngineError::from(error).message;
                return note(&inner, game_id, FLUSH_FAILED, message).await;
            }
        }
        drop(inner);
        sleep(RETRY_AFTER).await;
    }
}

pub(crate) async fn note(inner: &Inner, game_id: Uuid, code: &str, message: String) {
    let level = DiagnosticLevel::Warning;
    let noted = entry(
        level,
        DiagnosticSource::Engine,
        code,
        message,
        Some(game_id),
    );
    inner.log.record(vec![noted]).await;
}

#[cfg(test)]
#[path = "ipc_flush_tests.rs"]
mod tests;
