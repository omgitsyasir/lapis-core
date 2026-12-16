//! Play history from other devices (`protocol/v1/lapis-sync.md` §3.4): a session is written
//! once, by the device that played it. Applying one never touches the totals: playtime has its
//! own per-device ledger (§3.2).

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::Deserialize;
use uuid::Uuid;

use crate::Result;
use crate::codec::time_to_text;
use crate::op_clock::is_own_device;

/// The value of a `session` op.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SessionValue {
    pub game_id: Uuid,
    pub device_id: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    #[serde(default)]
    pub estimated: bool,
    #[serde(default)]
    pub app_id: Option<String>,
    #[serde(default)]
    pub intervals: Vec<[DateTime<Utc>; 2]>,
}

type Row = (String, String, String, Option<String>, bool, Option<String>);

/// Stores the session of `op`; a session of this device that has a row is left as it is (what
/// happened here is the truth). True when a row or an interval changed.
pub(crate) fn apply_session_in(
    tx: &Transaction<'_>,
    id: Uuid,
    value: &SessionValue,
) -> Result<bool> {
    let key = id.to_string();
    let existing: Option<Row> = tx
        .query_row(
            "SELECT game_id, device_id, started_at, ended_at, estimated, app_id
             FROM play_sessions WHERE id = ?1",
            [&key],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .optional()?;
    if existing.is_some() && is_own_device(tx, &value.device_id)? {
        return Ok(false);
    }
    let intervals: Vec<(String, String)> = value
        .intervals
        .iter()
        .map(|[start, end]| (time_to_text(*start), time_to_text(*end)))
        .collect();
    let row: Row = (
        value.game_id.to_string(),
        value.device_id.clone(),
        time_to_text(value.started_at),
        Some(time_to_text(value.ended_at)),
        value.estimated,
        value.app_id.clone(),
    );
    let mut before_intervals = stored_intervals(tx, &key)?;
    before_intervals.sort();
    let mut sorted = intervals.clone();
    sorted.sort();
    if existing.as_ref() == Some(&row) && before_intervals == sorted {
        return Ok(false);
    }
    tx.execute(
        "INSERT INTO play_sessions (id, game_id, device_id, started_at, ended_at, estimated, app_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(id) DO UPDATE SET game_id = excluded.game_id,
             device_id = excluded.device_id, started_at = excluded.started_at,
             ended_at = excluded.ended_at, estimated = excluded.estimated,
             app_id = excluded.app_id",
        params![key, row.0, row.1, row.2, row.3, row.4, row.5],
    )?;
    tx.execute("DELETE FROM play_intervals WHERE session_id = ?1", [&key])?;
    for (start, end) in &intervals {
        tx.execute(
            "INSERT INTO play_intervals (session_id, started_at, ended_at) VALUES (?1, ?2, ?3)",
            params![key, start, end],
        )?;
    }
    Ok(true)
}

fn stored_intervals(tx: &Transaction<'_>, session: &str) -> Result<Vec<(String, String)>> {
    let mut statement = tx.prepare(
        "SELECT started_at, ended_at FROM play_intervals
         WHERE session_id = ?1 AND ended_at IS NOT NULL",
    )?;
    let rows = statement.query_map([session], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
