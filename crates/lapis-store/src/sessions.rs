//! The `play_sessions` table and the per-device `playtime_totals` they add up to.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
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
        };
        self.write(|tx| {
            tx.execute(
                "INSERT INTO play_sessions (id, game_id, device_id, started_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    session.id.to_string(),
                    game_id.to_string(),
                    device_id,
                    time_to_text(started_at)
                ],
            )?;
            Ok(())
        })?;
        Ok(session)
    }

    /// Ends a session and adds it to its device's total. False if it had already ended, so
    /// it is never counted twice.
    pub fn end_session(&self, id: Uuid, ended_at: DateTime<Utc>) -> Result<bool> {
        self.write(|tx| {
            let session = tx
                .prepare("SELECT * FROM play_sessions WHERE id = ?1")?
                .query_and_then([id.to_string()], read_session)?
                .next()
                .transpose()?
                .ok_or_else(|| StoreError::not_found("play session", id))?;
            if session.ended_at.is_some() {
                return Ok(false);
            }

            tx.execute(
                "UPDATE play_sessions SET ended_at = ?2 WHERE id = ?1",
                params![id.to_string(), time_to_text(ended_at)],
            )?;
            // A clock that went backwards counts as zero.
            let seconds = (ended_at - session.started_at).num_seconds();
            let mut total = load_total(tx, session.game_id, &session.device_id)?;
            total.record_session(
                &session.device_id,
                session.started_at,
                u64::try_from(seconds).unwrap_or(0),
            );
            merge_ledger(tx, session.game_id, &total)?;
            Ok(true)
        })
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
    })
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;
    use crate::test_support::{at, game};

    #[test]
    fn ending_a_session_counts_it_once() {
        let store = Store::open_in_memory().unwrap();
        let id = store.upsert_game(&game(70)).unwrap();
        let session = store.start_session(id, "pc", at(0)).unwrap();
        let end = at(0) + Duration::seconds(90);

        assert!(store.end_session(session.id, end).unwrap());
        assert!(!store.end_session(session.id, end).unwrap());

        let ledger = store.game(id).unwrap().unwrap().playtime;
        assert_eq!((ledger.total_seconds(), ledger.session_count()), (90, 1));
        assert_eq!(store.sessions(id).unwrap()[0].ended_at, Some(end));
    }

    #[test]
    fn sessions_need_a_game_and_go_with_it() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.start_session(Uuid::new_v4(), "pc", at(0)).is_err());
        assert!(store.end_session(Uuid::new_v4(), at(0)).is_err());

        let id = store.upsert_game(&game(70)).unwrap();
        store.start_session(id, "pc", at(0)).unwrap();
        store.delete_game(id).unwrap();
        assert!(store.sessions(id).unwrap().is_empty());
    }
}
