//! What is kept for each run that talks: the api names it has used, its rich presence
//! throttle and the save flush it is waiting for.

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use lapis_domain::{DiagnosticLevel, DiagnosticSource};
use lapis_launch::{FlushOutcome, FlushSkip, LaunchError};
use lapis_rpc::{RichPresence, Token};
use lapis_saves::SavesError;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, sleep_until};
use uuid::Uuid;

use crate::diagnostics::entry;
use crate::engine::Inner;
use crate::{EngineError, EngineEvent};

/// The most different achievement names one run may report.
const MAX_NAMES: usize = 10_000;
/// How often the host hears a run's rich presence.
const PRESENCE_EVERY: Duration = Duration::from_secs(1);
/// A burst of flush requests is waited out for at most this many delays.
const FLUSH_CAP: u32 = 5;
const FLUSH_RETRIES: u32 = 3;
const RETRY_AFTER: Duration = Duration::from_secs(1);

/// A task that goes with the run it works for.
#[derive(Debug)]
struct Owned(JoinHandle<()>);

impl Drop for Owned {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Debug, Default)]
struct Run {
    token: Option<Token>,
    names: HashSet<String>,
    presence_sent: Option<Instant>,
    presence_next: Option<RichPresence>,
    presence_timer: Option<Owned>,
    /// When the first request of the burst came, and when the flush is due.
    flush_due: Option<(Instant, Instant)>,
    flush_task: Option<Owned>,
    skip_noted: bool,
}

#[derive(Debug)]
pub(crate) struct Runs {
    flush_delay: Duration,
    games: Mutex<HashMap<Uuid, Run>>,
}

impl Runs {
    pub(crate) fn new(flush_delay: Duration) -> Self {
        Self {
            flush_delay,
            games: Mutex::default(),
        }
    }

    fn games(&self) -> MutexGuard<'_, HashMap<Uuid, Run>> {
        // What a panic could leave half changed is only a throttle or a timer.
        self.games.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Drops what is pending for the game unless it belongs to `current`.
    pub(crate) fn retain(&self, game_id: Uuid, current: Option<&Token>) {
        let mut games = self.games();
        if games
            .get(&game_id)
            .is_some_and(|run| run.token.as_ref() != current)
        {
            games.remove(&game_id);
        }
    }

    pub(crate) fn clear(&self) {
        self.games().clear();
    }

    /// Whether the run may report `name`: one it has, or one more.
    pub(crate) fn admit_name(&self, game_id: Uuid, token: &Token, name: &str) -> bool {
        let mut games = self.games();
        let names = &mut of(&mut games, game_id, token).names;
        if names.contains(name) {
            return true;
        }
        names.len() < MAX_NAMES && names.insert(name.to_owned())
    }

    /// Tells the host now, or the newest of them when the second is over.
    pub(crate) fn presence(
        self: &Arc<Self>,
        inner: &Weak<Inner>,
        game_id: Uuid,
        token: &Token,
        presence: RichPresence,
    ) {
        let mut games = self.games();
        let run = of(&mut games, game_id, token);
        let due = run.presence_sent.map(|sent| sent + PRESENCE_EVERY);
        let now = Instant::now();
        if run.presence_timer.is_none() && due.is_none_or(|due| now >= due) {
            run.presence_sent = Some(now);
            publish(inner, game_id, presence);
            return;
        }
        run.presence_next = Some(presence);
        if run.presence_timer.is_none() {
            let (runs, inner, token) = (Arc::clone(self), inner.clone(), token.clone());
            let due = due.unwrap_or(now);
            run.presence_timer = Some(Owned(tokio::spawn(async move {
                sleep_until(due).await;
                let mut games = runs.games();
                let Some(run) = current(&mut games, game_id, &token) else {
                    return;
                };
                run.presence_sent = Some(Instant::now());
                if let Some(presence) = run.presence_next.take() {
                    publish(&inner, game_id, presence);
                }
                run.presence_timer = None;
            })));
        }
    }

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

/// The game's entry, started afresh for a new run.
fn of<'a>(games: &'a mut HashMap<Uuid, Run>, game_id: Uuid, token: &Token) -> &'a mut Run {
    let run = games.entry(game_id).or_default();
    if run.token.as_ref() != Some(token) {
        *run = Run {
            token: Some(token.clone()),
            ..Run::default()
        };
    }
    run
}

fn current<'a>(
    games: &'a mut HashMap<Uuid, Run>,
    game_id: Uuid,
    token: &Token,
) -> Option<&'a mut Run> {
    let run = games.get_mut(&game_id);
    run.filter(|run| run.token.as_ref() == Some(token))
}

fn publish(inner: &Weak<Inner>, game_id: Uuid, presence: RichPresence) {
    if let Some(inner) = inner.upgrade() {
        inner.publish(EngineEvent::RichPresence {
            game_id,
            platform: presence.platform,
            status: presence.status,
            fields: presence.fields,
        });
    }
}

/// Flushes each burst once it has settled, one at a time, and ends when none is waiting.
async fn flush_when_due(runs: Arc<Runs>, inner: Weak<Inner>, game_id: Uuid, token: Token) {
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
                    None
                }
                Some((_, due)) => Some(due),
            }
        };
        match due {
            Some(due) => sleep_until(due).await,
            None => flush(&runs, &inner, game_id, &token).await,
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

async fn flush(runs: &Runs, inner: &Weak<Inner>, game_id: Uuid, token: &Token) {
    let mut tries = 0;
    loop {
        let Some(inner) = inner.upgrade() else {
            return;
        };
        match inner.launcher.flush_saves(game_id).await {
            Ok(FlushOutcome::Saved(_)) => return inner.changed(game_id),
            Ok(FlushOutcome::Unchanged | FlushOutcome::Skipped(FlushSkip::NotRunning)) => return,
            Ok(FlushOutcome::Skipped(reason)) => {
                if runs.note_skip(game_id, token) {
                    let message = format!("the saves were not recorded during the run: {reason:?}");
                    note(&inner, game_id, "ipc.flushSkipped", message).await;
                }
                return;
            }
            Err(LaunchError::ShuttingDown) => return,
            Err(error) if passing(&error) && tries < FLUSH_RETRIES => tries += 1,
            Err(error) => {
                let message = EngineError::from(error).message;
                return note(&inner, game_id, "ipc.flushFailed", message).await;
            }
        }
        drop(inner);
        sleep(RETRY_AFTER).await;
    }
}

async fn note(inner: &Inner, game_id: Uuid, code: &str, message: String) {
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
