//! One pass for one instance, in the order of `protocol/v1/lapis-sync.md` §6.6: status, pull,
//! blobs, push.

use std::sync::Arc;

use chrono::{Duration, Utc};
use lapis_domain::Dataset;
use uuid::Uuid;

use crate::engine::Inner;
use crate::remote_codes::NOT_RUNNING;
use crate::sync_backoff::Ended;
use crate::sync_blobs::fetch_step;
use crate::sync_conductor::RunningPass;
use crate::sync_devices::write_last_sync;
use crate::sync_dto::{RemotePassReport, SyncEventError, SyncEventState};
use crate::sync_effects::blocking;
use crate::sync_pull::pull;
use crate::sync_push::push;
use crate::sync_state::announce_changes;
use crate::sync_transport::{OFFLINE, QUOTA_EXCEEDED, SyncTransport, TransportState};
use crate::sync_work::{PassFail, PassWork};
use crate::{EngineError, EngineEvent};

/// How stale the record of a device's last sync may get before a pass rewrites it.
const LAST_SYNC_EVERY: Duration = Duration::hours(1);

/// What a pass covers.
#[derive(Debug, Clone)]
pub(crate) struct PassScope {
    /// The game a post-exit pass is for.
    pub game: Option<Uuid>,
    /// Empty: everything the instance carries.
    pub datasets: Vec<Dataset>,
}

impl PassScope {
    pub(crate) fn full() -> Self {
        Self {
            game: None,
            datasets: Vec::new(),
        }
    }

    /// The saves of `game` only: no blob downloads, only the saves datasets move.
    pub(crate) fn game_saves(game: Uuid) -> Self {
        Self {
            game: Some(game),
            datasets: vec![Dataset::Saves],
        }
    }
}

enum Outcome {
    /// Ran to the end.
    Done { degraded: bool },
    /// The instance wasn't in a state to sync; that was reported.
    Refused,
}

fn announce(
    inner: &Inner,
    remote_id: &str,
    state: SyncEventState,
    games: Option<Vec<Uuid>>,
    datasets: Option<Vec<Dataset>>,
    error: Option<SyncEventError>,
) {
    inner.sync.set_last(remote_id, state);
    inner.publish(EngineEvent::SyncStateChanged {
        state,
        remote_id: Some(remote_id.to_owned()),
        game_ids: games,
        datasets,
        error,
    });
}

/// What a pass of `scope` moves of what the instance carries now.
fn scoped(transport: &dyn SyncTransport, scope: &PassScope) -> Vec<Dataset> {
    let carried = transport.datasets();
    match scope.datasets.is_empty() {
        true => carried,
        false => carried
            .into_iter()
            .filter(|d| scope.datasets.contains(d))
            .collect(),
    }
}

/// Runs one pass, waiting for an earlier one of the same instance first, and reports how it
/// went. Never fails: a failure is the report.
pub(crate) async fn run_pass(
    inner: Arc<Inner>,
    transport: Arc<dyn SyncTransport>,
    scope: PassScope,
) -> RemotePassReport {
    let remote_id = transport.remote_id().to_owned();
    let serial = inner.sync.pass_lock(&remote_id);
    let _one_at_a_time = serial.lock().await;
    let mut datasets = scoped(&*transport, &scope);
    let running = inner.sync.begin(RunningPass {
        game: scope.game,
        datasets: datasets.clone(),
    });
    let mut report = RemotePassReport::new(&remote_id);
    let mut work = PassWork::default();
    let mut stopping = inner.stopping.subscribe();
    let outcome = tokio::select! {
        done = steps(&inner, &*transport, &scope, &mut datasets, &mut work, &mut report) => done,
        _ = stopping.wait_for(|stopping| *stopping) => {
            Err(PassFail::from(EngineError::shutting_down()))
        }
    };
    let games = scope.game.map(|game| vec![game]);
    drop(running);
    let mut ended = Ended::Ok;
    match outcome {
        Ok(Outcome::Done { degraded }) => {
            let state = match degraded {
                true => SyncEventState::Degraded,
                false => SyncEventState::Synced,
            };
            let moved: Vec<Uuid> = work.moved.iter().copied().collect();
            // What the merge announced is not announced twice; what only left is.
            for game in work.moved.difference(&work.announced) {
                inner.changed(*game);
            }
            let games = games.or((!moved.is_empty()).then_some(moved));
            report.state = state;
            announce(&inner, &remote_id, state, games, Some(datasets), None);
        }
        Ok(Outcome::Refused) => ended = refused(&report),
        Err(fail) => {
            ended = Ended::of_failure(&fail.code, fail.retryable);
            let state = match fail.code == OFFLINE {
                true => SyncEventState::Offline,
                false => SyncEventState::Error,
            };
            note_failure(&inner, &remote_id, &fail.code).await;
            let error = SyncEventError {
                code: fail.code,
                message: fail.message,
            };
            report.state = state;
            report.error = Some(error.clone());
            announce(
                &inner,
                &remote_id,
                state,
                games,
                Some(datasets),
                Some(error),
            );
        }
    }
    // The folders are the sidecar's to fill during a pass, nobody's after it.
    crate::remote_staging::clear_instance(&inner, &remote_id).await;
    if !*inner.stopping.borrow() {
        inner
            .sync
            .backoff
            .report(&remote_id, ended, tokio::time::Instant::now());
    }
    announce_changes(&inner, &work.moved).await;
    report.pulled = work.pulled;
    report.pushed = work.pushed;
    report.applied = work.applied;
    report.conflicts = work.conflicts;
    report.missing_blobs = work.missing_blobs;
    report
}

/// How a pass that was refused at the status call counts for the schedule.
fn refused(report: &RemotePassReport) -> Ended {
    let code = report.error.as_ref().map(|e| e.code.as_str());
    match (report.state, code) {
        (SyncEventState::Offline, _) | (_, Some(NOT_RUNNING)) => Ended::Retryable,
        _ => Ended::NeedsUser,
    }
}

async fn note_failure(inner: &Arc<Inner>, remote_id: &str, code: &str) {
    let (id, code) = (remote_id.to_owned(), code.to_owned());
    let _ = blocking(inner, move |inner| {
        Ok(inner.store.note_pass(&id, false, Utc::now(), Some(&code))?)
    })
    .await;
}

async fn steps(
    inner: &Arc<Inner>,
    transport: &dyn SyncTransport,
    scope: &PassScope,
    datasets: &mut Vec<Dataset>,
    work: &mut PassWork,
    report: &mut RemotePassReport,
) -> Result<Outcome, PassFail> {
    let remote_id = transport.remote_id().to_owned();
    let status = transport.status().await?;
    let (state, fallback) = match status.state {
        TransportState::Ok | TransportState::Degraded => (None, ""),
        TransportState::Offline => (Some(SyncEventState::Offline), OFFLINE),
        TransportState::AuthRequired => {
            (Some(SyncEventState::AuthRequired), "remote.auth-required")
        }
        TransportState::Locked => (Some(SyncEventState::Locked), "remote.locked"),
        TransportState::Error => (Some(SyncEventState::Error), "remote.error"),
    };
    if let Some(state) = state {
        let code = status.code.unwrap_or_else(|| fallback.to_owned());
        note_failure(inner, &remote_id, &code).await;
        let message = format!("{} can't be synced with now: {code}", transport.name());
        let error = SyncEventError { code, message };
        report.state = state;
        report.error = Some(error.clone());
        announce(inner, &remote_id, state, None, None, Some(error));
        return Ok(Outcome::Refused);
    }
    // The status just read may be the first to say the instance encrypts.
    *datasets = scoped(transport, scope);
    let games = scope.game.map(|game| vec![game]);
    announce(
        inner,
        &remote_id,
        SyncEventState::Syncing,
        games,
        Some(datasets.to_vec()),
        None,
    );
    // A whole-library pass is told by `syncStateChanged`; a game's own pass shows on the game.
    if scope.game.is_some() {
        announce_changes(inner, &Default::default()).await;
    }
    pull(inner, transport, work).await?;
    if scope.game.is_none() {
        crate::sync_initial::pulled(inner, datasets).await;
        fetch_step(inner, transport, work).await?;
        write_last_sync(inner, LAST_SYNC_EVERY).await?;
    }
    push(inner, transport, datasets, work).await?;
    if work.quota_hit {
        return Err(PassFail {
            code: QUOTA_EXCEEDED.to_owned(),
            message: format!("{} has no room for more blobs", transport.name()),
            retryable: false,
        });
    }
    let id = remote_id.clone();
    blocking(inner, move |inner| {
        Ok(inner.store.note_pass(&id, true, Utc::now(), None)?)
    })
    .await?;
    Ok(Outcome::Done {
        degraded: status.state == TransportState::Degraded,
    })
}

#[cfg(test)]
#[path = "sync_pass_tests.rs"]
mod tests;
