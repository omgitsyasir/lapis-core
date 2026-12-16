//! Ending the sessions of a run nobody saw end. The game is taken to have run until it was
//! last seen, or until it last wrote a save, if that is later.

use std::path::Path;

use chrono::{DateTime, Utc};
use lapis_domain::{GameEntity, PlaySession};
use lapis_saves::{HostEnv, ResolveContext, newest_write};
use lapis_store::{Closed, Store};
use sysinfo::System;
use uuid::Uuid;

use crate::postexit::{RunRecord, run_record_key};
use crate::prelaunch::resolve_saves;
use crate::{RecoveryFailure, Result};

/// When the host started; `None` if it isn't known.
pub(crate) fn boot_time() -> Option<DateTime<Utc>> {
    let seconds = i64::try_from(System::boot_time()).ok()?;
    DateTime::from_timestamp(seconds, 0).filter(|_| seconds > 0)
}

/// What the saves of a recorded run resolve against, and their fingerprint before it.
pub(crate) fn run_context(
    host: &HostEnv,
    game: &GameEntity,
    record: RunRecord,
) -> Option<(ResolveContext, Option<String>)> {
    let context = ResolveContext {
        env: host.clone(),
        runtime: record.runtime,
        install_dir: game.install_dir.clone()?,
        prefix: record.prefix,
        users: record.users,
    };
    Some((context, record.fingerprint))
}

/// What closing a game's open sessions came to.
#[derive(Debug, Default)]
pub(crate) struct Closing {
    /// Sessions ended at an estimated time and counted.
    pub estimated: Vec<Uuid>,
    /// Sessions closed without being counted.
    pub abandoned: Vec<Uuid>,
    pub failed: Vec<RecoveryFailure>,
}

/// Closes the `open` sessions of one game, none of which has a process any more. The recorded
/// one, else the newest, is the run and gets the estimate; the rest are not counted, so that
/// no time counts twice. `now` must be from before anything was thawed.
pub(crate) fn close_runs(
    store: &Store,
    host: &HostEnv,
    data_dir: &Path,
    game_id: Uuid,
    // Oldest first, as the store lists them.
    mut open: Vec<PlaySession>,
    now: DateTime<Utc>,
    closing: &mut Closing,
) {
    let record: Option<RunRecord> = store.setting(&run_record_key(game_id)).ok().flatten();
    let recorded = record
        .as_ref()
        .and_then(|r| open.iter().position(|s| s.id == r.session_id));
    let run = recorded
        .or_else(|| open.len().checked_sub(1))
        .map(|index| open.remove(index));

    if let Some(session) = run {
        let record = record.filter(|_| recorded.is_some());
        close_run(
            store,
            host,
            data_dir,
            &session,
            record,
            now,
            boot_time(),
            closing,
        );
    }
    for stale in open {
        abandon(store, &stale, closing);
    }
}

/// Ends the session of a run with the best estimate there is.
#[allow(clippy::too_many_arguments)]
fn close_run(
    store: &Store,
    host: &HostEnv,
    data_dir: &Path,
    session: &PlaySession,
    record: Option<RunRecord>,
    now: DateTime<Utc>,
    boot: Option<DateTime<Utc>>,
    closing: &mut Closing,
) {
    // From before sessions were seen: there is nothing to go by.
    let Some(last_seen) = session.last_seen else {
        return abandon(store, session, closing);
    };
    // A save made after a restart says nothing about this run.
    let cap = boot.filter(|boot| *boot > last_seen);
    let cap = cap.map_or(now, |boot| boot.min(now));
    let written = match last_write(store, host, data_dir, session.game_id, record, cap) {
        Ok(written) => written,
        Err(error) => {
            closing.fail(session.game_id, error);
            None
        }
    };
    let evidence = written.map_or(last_seen, |written| written.max(last_seen));
    match store.close_session_estimated(session.id, evidence, cap) {
        Ok(Closed::Counted(_)) => closing.estimated.push(session.id),
        Ok(Closed::Abandoned) => closing.abandoned.push(session.id),
        Ok(Closed::AlreadyEnded) => {}
        Err(error) => closing.fail(session.game_id, error),
    }
}

/// When the run last wrote a save, no later than `cap`. `None` when where it saved isn't
/// known.
fn last_write(
    store: &Store,
    host: &HostEnv,
    data_dir: &Path,
    game_id: Uuid,
    record: Option<RunRecord>,
    cap: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>> {
    let (Some(record), Some(game)) = (record, store.game(game_id)?) else {
        return Ok(None);
    };
    let Some((context, _)) = run_context(host, &game, record) else {
        return Ok(None);
    };
    let Some(resolution) = resolve_saves(&context, &game, data_dir)? else {
        return Ok(None);
    };
    Ok(newest_write(&resolution.locations, cap)?)
}

fn abandon(store: &Store, session: &PlaySession, closing: &mut Closing) {
    match store.abandon_session(session.id) {
        Ok(true) => closing.abandoned.push(session.id),
        Ok(false) => {}
        Err(error) => closing.fail(session.game_id, error),
    }
}

impl Closing {
    fn fail(&mut self, game_id: Uuid, error: impl ToString) {
        self.failed.push(RecoveryFailure {
            game_id: Some(game_id),
            reason: error.to_string(),
        });
    }
}

#[cfg(test)]
#[path = "estimate_tests.rs"]
mod tests;
