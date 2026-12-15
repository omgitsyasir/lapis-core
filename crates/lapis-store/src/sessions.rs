//! The `play_sessions` table and the per-device `playtime_totals` they add up to.

use std::collections::HashMap;

use chrono::{DateTime, TimeDelta, Utc};
use lapis_domain::{DevicePlaytime, PlaySession, PlaytimeLedger};
use rusqlite::{Row, Transaction, params};
use uuid::Uuid;

use crate::codec::{
    from_sql_int, opt_time_from_text, time_from_text, time_to_text, to_sql_int, uuid_from_text,
};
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
            count_session(tx, &session).map(Some)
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

/// Writes each device's total, keeping whichever side is higher.
pub(crate) fn merge_ledger(
    tx: &Transaction<'_>,
    game_id: Uuid,
    ledger: &PlaytimeLedger,
) -> Result<()> {
    let mut statement = tx.prepare(
        "INSERT INTO playtime_totals
             (game_id, device_id, seconds, sessions, first_played, last_played)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(game_id, device_id) DO UPDATE SET
             seconds = max(seconds, excluded.seconds),
             sessions = max(sessions, excluded.sessions),
             first_played = min(coalesce(first_played, excluded.first_played),
                                coalesce(excluded.first_played, first_played)),
             last_played = max(coalesce(last_played, excluded.last_played),
                               coalesce(excluded.last_played, last_played))",
    )?;
    for (device, total) in &ledger.devices {
        statement.execute(params![
            game_id.to_string(),
            device,
            to_sql_int("playtime_totals.seconds", total.seconds)?,
            to_sql_int("playtime_totals.sessions", total.sessions)?,
            total.first_played.map(time_to_text),
            total.last_played.map(time_to_text),
        ])?;
    }
    Ok(())
}

/// The ledgers of one game, or of all games.
pub(crate) fn load_ledgers(
    tx: &Transaction<'_>,
    game_id: Option<Uuid>,
) -> Result<HashMap<Uuid, PlaytimeLedger>> {
    let mut statement =
        tx.prepare("SELECT * FROM playtime_totals WHERE ?1 IS NULL OR game_id = ?1")?;
    let rows = statement.query_and_then([game_id.map(|id| id.to_string())], |row| {
        let game = uuid_from_text("playtime_totals.game_id", &row.get::<_, String>("game_id")?)?;
        Ok::<_, StoreError>((game, row.get::<_, String>("device_id")?, read_total(row)?))
    })?;

    let mut ledgers: HashMap<Uuid, PlaytimeLedger> = HashMap::new();
    for row in rows {
        let (game, device, total) = row?;
        ledgers
            .entry(game)
            .or_default()
            .devices
            .insert(device, total);
    }
    Ok(ledgers)
}

/// One device's total as a ledger holding only that device.
fn load_total(tx: &Transaction<'_>, game_id: Uuid, device_id: &str) -> Result<PlaytimeLedger> {
    let total = tx
        .prepare("SELECT * FROM playtime_totals WHERE game_id = ?1 AND device_id = ?2")?
        .query_and_then(params![game_id.to_string(), device_id], read_total)?
        .next()
        .transpose()?;

    let mut ledger = PlaytimeLedger::default();
    if let Some(total) = total {
        ledger.devices.insert(device_id.to_owned(), total);
    }
    Ok(ledger)
}

fn read_total(row: &Row<'_>) -> Result<DevicePlaytime> {
    Ok(DevicePlaytime {
        seconds: from_sql_int("playtime_totals.seconds", row.get("seconds")?)?,
        sessions: from_sql_int("playtime_totals.sessions", row.get("sessions")?)?,
        first_played: opt_time_from_text("playtime_totals.first_played", row.get("first_played")?)?,
        last_played: opt_time_from_text("playtime_totals.last_played", row.get("last_played")?)?,
    })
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
