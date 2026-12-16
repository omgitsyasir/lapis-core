//! The `play_sessions` table and the per-device `playtime_totals` they add up to.

use chrono::{DateTime, TimeDelta, Utc};
use lapis_domain::PlaySession;
use rusqlite::{Row, Transaction, params};
use uuid::Uuid;

use crate::codec::{
    from_sql_int, opt_time_from_text, time_from_text, time_to_text, to_sql_int, uuid_from_text,
};
use crate::op_emit::session_op_in;
use crate::playtime_rows::{load_total, merge_ledger};
use crate::{Result, Store, StoreError};

impl Store {
    pub fn start_session(
        &self,
        game_id: Uuid,
        device_id: &str,
        started_at: DateTime<Utc>,
    ) -> Result<PlaySession> {
        let session = PlaySession {
            id: Uuid::new_v4(),
            game_id,
            device_id: device_id.to_owned(),
            started_at,
            ended_at: None,
            pid: None,
            process_started: None,
            last_seen: Some(started_at),
            estimated: false,
            app_id: None,
        };
        self.write(|tx| {
            tx.execute(
                "INSERT INTO play_sessions (id, game_id, device_id, started_at, last_seen)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                params![
                    session.id.to_string(),
                    game_id.to_string(),
                    device_id,
                    time_to_text(started_at)
                ],
            )?;
            tx.execute(
                "INSERT INTO play_intervals (session_id, started_at) VALUES (?1, ?2)",
                params![session.id.to_string(), time_to_text(started_at)],
            )?;
            Ok(())
        })?;
        Ok(session)
    }

    /// Ends a session and adds the time it wasn't suspended to its device's total,
    /// returning that time in seconds. `None` if it had already ended, so it is never
    /// counted twice.
    pub fn end_session(&self, id: Uuid, ended_at: DateTime<Utc>) -> Result<Option<u64>> {
        self.write(|tx| {
            let session = session_in(tx, id)?;
            if session.ended_at.is_some() {
                return Ok(None);
            }

            tx.execute(
                "UPDATE play_sessions SET ended_at = ?2 WHERE id = ?1",
                params![id.to_string(), time_to_text(ended_at)],
            )?;
            tx.execute(
                "UPDATE play_intervals SET ended_at = ?2
                 WHERE session_id = ?1 AND ended_at IS NULL",
                params![id.to_string(), time_to_text(ended_at)],
            )?;
            let seconds = count_session(tx, &session)?;
            session_op_in(tx, &id.to_string())?;
            Ok(Some(seconds))
        })
    }

    /// Records the process a session is watching.
    pub fn set_session_process(
        &self,
        id: Uuid,
        pid: u32,
        process_started: Option<u64>,
    ) -> Result<()> {
        let started = process_started
            .map(|s| to_sql_int("play_sessions.process_started", s))
            .transpose()?;
        self.write(|tx| {
            let changed = tx.execute(
                "UPDATE play_sessions SET pid = ?2, process_started = ?3 WHERE id = ?1",
                params![id.to_string(), pid, started],
            )?;
            if changed == 0 {
                return Err(StoreError::not_found("play session", id));
            }
            Ok(())
        })
    }

    /// Records the game's id on its platform, as the game said it over IPC.
    pub fn set_session_app_id(&self, id: Uuid, app_id: Option<&str>) -> Result<()> {
        self.write(|tx| {
            let changed = tx.execute(
                "UPDATE play_sessions SET app_id = ?2 WHERE id = ?1",
                params![id.to_string(), app_id],
            )?;
            if changed == 0 {
                return Err(StoreError::not_found("play session", id));
            }
            Ok(())
        })
    }

    /// Every session still marked as running, oldest first.
    pub fn list_open_sessions(&self) -> Result<Vec<PlaySession>> {
        self.read(|tx| {
            tx.prepare("SELECT * FROM play_sessions WHERE ended_at IS NULL ORDER BY started_at")?
                .query_and_then([], read_session)?
                .collect()
        })
    }

    /// Closes a session whose end was never seen, without counting it. False if it had
    /// already ended.
    pub fn abandon_session(&self, id: Uuid) -> Result<bool> {
        self.write(|tx| abandon_in(tx, id))
    }

    /// A game's sessions, newest first.
    pub fn sessions(&self, game_id: Uuid) -> Result<Vec<PlaySession>> {
        self.read(|tx| {
            tx.prepare("SELECT * FROM play_sessions WHERE game_id = ?1 ORDER BY started_at DESC")?
                .query_and_then([game_id.to_string()], read_session)?
                .collect()
        })
    }
}

pub(crate) fn session_in(tx: &Transaction<'_>, id: Uuid) -> Result<PlaySession> {
    tx.prepare("SELECT * FROM play_sessions WHERE id = ?1")?
        .query_and_then([id.to_string()], read_session)?
        .next()
        .transpose()?
        .ok_or_else(|| StoreError::not_found("play session", id))
}

/// Ends an open session without counting it. False if it had already ended.
pub(crate) fn abandon_in(tx: &Transaction<'_>, id: Uuid) -> Result<bool> {
    let changed = tx.execute(
        "UPDATE play_sessions SET ended_at = started_at
         WHERE id = ?1 AND ended_at IS NULL",
        [id.to_string()],
    )?;
    if changed > 0 {
        tx.execute(
            "DELETE FROM play_intervals WHERE session_id = ?1",
            [id.to_string()],
        )?;
    }
    Ok(changed > 0)
}

/// Adds a session that has just ended to its device's total, returning the seconds it ran.
pub(crate) fn count_session(tx: &Transaction<'_>, session: &PlaySession) -> Result<u64> {
    let seconds = played_seconds(tx, session.id)?;
    let mut total = load_total(tx, session.game_id, &session.device_id)?;
    total.record_session(&session.device_id, session.started_at, seconds);
    merge_ledger(tx, session.game_id, &total)?;
    Ok(seconds)
}

/// The closed intervals of a session added up, then cut to whole seconds. A clock that
/// went backwards counts as zero.
fn played_seconds(tx: &Transaction<'_>, session_id: Uuid) -> Result<u64> {
    let mut statement = tx.prepare(
        "SELECT started_at, ended_at FROM play_intervals
         WHERE session_id = ?1 AND ended_at IS NOT NULL",
    )?;
    let intervals = statement.query_and_then([session_id.to_string()], |row| {
        let started: String = row.get("started_at")?;
        let ended: String = row.get("ended_at")?;
        let started = time_from_text("play_intervals.started_at", &started)?;
        let ended = time_from_text("play_intervals.ended_at", &ended)?;
        Ok::<_, StoreError>((ended - started).max(TimeDelta::zero()))
    })?;
    let mut total = TimeDelta::zero();
    for interval in intervals {
        total += interval?;
    }
    Ok(u64::try_from(total.num_seconds()).unwrap_or(0))
}

fn read_session(row: &Row<'_>) -> Result<PlaySession> {
    Ok(PlaySession {
        id: uuid_from_text("play_sessions.id", &row.get::<_, String>("id")?)?,
        game_id: uuid_from_text("play_sessions.game_id", &row.get::<_, String>("game_id")?)?,
        device_id: row.get("device_id")?,
        started_at: time_from_text(
            "play_sessions.started_at",
            &row.get::<_, String>("started_at")?,
        )?,
        ended_at: opt_time_from_text("play_sessions.ended_at", row.get("ended_at")?)?,
        pid: row.get("pid")?,
        process_started: row
            .get::<_, Option<i64>>("process_started")?
            .map(|s| from_sql_int("play_sessions.process_started", s))
            .transpose()?,
        last_seen: opt_time_from_text("play_sessions.last_seen", row.get("last_seen")?)?,
        estimated: row.get("estimated")?,
        app_id: row.get("app_id")?,
    })
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;
