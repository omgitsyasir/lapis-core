//! What is known about a session while it runs, ending one nobody saw end, and reading play
//! history back.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use lapis_domain::PlayInterval;
use rusqlite::{Row, params};
use uuid::Uuid;

use crate::alias_view::{AliasView, shown_in};
use crate::codec::{opt_time_from_text, time_from_text, time_to_text, uuid_from_text};
use crate::op_emit::session_op_in;
use crate::sessions::{abandon_in, count_session, session_in};
use crate::{Result, Store};

/// What [`Store::close_session_estimated`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    /// Ended and added to the playtime, with this many seconds.
    Counted(u64),
    /// Nothing says it ran, so it was closed without being counted.
    Abandoned,
    AlreadyEnded,
}

impl Store {
    /// Notes that an open session's game was running at `at`. False if the session isn't
    /// open.
    pub fn touch_session(&self, id: Uuid, at: DateTime<Utc>) -> Result<bool> {
        self.write(|tx| {
            let changed = tx.execute(
                "UPDATE play_sessions SET last_seen = ?2 WHERE id = ?1 AND ended_at IS NULL",
                params![id.to_string(), time_to_text(at)],
            )?;
            Ok(changed > 0)
        })
    }

    /// Ends a session whose end nobody saw: at `evidence` that the game still ran, or later
    /// if the session is known to have, but never after `cap`. What it ran up to then is
    /// counted and the session marked as estimated; with nothing to count it is abandoned.
    pub fn close_session_estimated(
        &self,
        id: Uuid,
        evidence: DateTime<Utc>,
        cap: DateTime<Utc>,
    ) -> Result<Closed> {
        self.write(|tx| {
            let session = session_in(tx, id)?;
            if session.ended_at.is_some() {
                return Ok(Closed::AlreadyEnded);
            }
            let key = id.to_string();
            let latest: Option<String> = tx.query_row(
                "SELECT max(ended_at) FROM play_intervals WHERE session_id = ?1",
                [&key],
                |row| row.get(0),
            )?;
            let latest = opt_time_from_text("play_intervals.ended_at", latest)?;
            let end = latest.map_or(evidence, |t| t.max(evidence)).min(cap);

            let bounds = params![key, time_to_text(end)];
            tx.execute(
                "DELETE FROM play_intervals WHERE session_id = ?1 AND started_at >= ?2",
                bounds,
            )?;
            tx.execute(
                "UPDATE play_intervals SET ended_at = ?2
                 WHERE session_id = ?1 AND (ended_at IS NULL OR ended_at > ?2)",
                bounds,
            )?;
            if end <= session.started_at {
                abandon_in(tx, id)?;
                return Ok(Closed::Abandoned);
            }
            tx.execute(
                "UPDATE play_sessions SET ended_at = ?2, estimated = 1 WHERE id = ?1",
                bounds,
            )?;
            let seconds = count_session(tx, &session)?;
            session_op_in(tx, &key)?;
            Ok(Closed::Counted(seconds))
        })
    }

    /// The stretches of play that overlap `[from, to)`, of one game or of all, whole and in
    /// the order they started. A game's group of aliased records counts as one: the intervals
    /// of every member are reported, under the id the group is shown by.
    pub fn play_intervals(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        game: Option<Uuid>,
    ) -> Result<Vec<PlayInterval>> {
        self.read(|tx| {
            let view = AliasView::load(tx)?;
            let members = game.map(|id| serde_json::json!(view.group(id)).to_string());
            let mut intervals: Vec<PlayInterval> = tx
                .prepare(
                    "SELECT i.session_id, s.game_id, s.device_id, i.started_at, i.ended_at,
                            s.estimated
                     FROM play_intervals i JOIN play_sessions s ON s.id = i.session_id
                     WHERE i.started_at < ?2 AND (i.ended_at IS NULL OR i.ended_at > ?1)
                           AND (?3 IS NULL OR s.game_id IN (SELECT value FROM json_each(?3)))
                     ORDER BY i.started_at",
                )?
                .query_and_then(
                    params![time_to_text(from), time_to_text(to), members],
                    read_interval,
                )?
                .collect::<Result<_>>()?;
            if !view.is_empty() {
                let mut shown: HashMap<Uuid, Uuid> = HashMap::new();
                for interval in &mut intervals {
                    let id = interval.game_id;
                    if let Some(known) = shown.get(&id) {
                        interval.game_id = *known;
                        continue;
                    }
                    let found = shown_in(tx, &view, id)?;
                    shown.insert(id, found);
                    interval.game_id = found;
                }
            }
            Ok(intervals)
        })
    }
}

fn read_interval(row: &Row<'_>) -> Result<PlayInterval> {
    let session: String = row.get("session_id")?;
    let game: String = row.get("game_id")?;
    let started: String = row.get("started_at")?;
    Ok(PlayInterval {
        session_id: uuid_from_text("play_intervals.session_id", &session)?,
        game_id: uuid_from_text("play_sessions.game_id", &game)?,
        device_id: row.get("device_id")?,
        started_at: time_from_text("play_intervals.started_at", &started)?,
        ended_at: opt_time_from_text("play_intervals.ended_at", row.get("ended_at")?)?,
        estimated: row.get("estimated")?,
    })
}
