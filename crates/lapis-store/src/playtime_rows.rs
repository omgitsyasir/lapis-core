//! The per-device `playtime_totals` ledger: a grow-only counter per game and device.

use std::collections::HashMap;

use lapis_domain::{DevicePlaytime, PlaytimeLedger};
use rusqlite::{Row, Transaction, params};
use uuid::Uuid;

use crate::codec::{from_sql_int, opt_time_from_text, time_to_text, to_sql_int, uuid_from_text};
use crate::op_emit::playtime_op_in;
use crate::{Result, StoreError};

/// Writes each device's total, keeping whichever side is higher. A change to this device's
/// own total appends its op.
pub(crate) fn merge_ledger(
    tx: &Transaction<'_>,
    game_id: Uuid,
    ledger: &PlaytimeLedger,
) -> Result<()> {
    merge_rows_in(tx, game_id, ledger, true).map(drop)
}

/// [`merge_ledger`], appending no op unless `emit`. True when a row changed. A received
/// ledger is merged with `emit` off: it is already in the log.
pub(crate) fn merge_rows_in(
    tx: &Transaction<'_>,
    game_id: Uuid,
    ledger: &PlaytimeLedger,
    emit: bool,
) -> Result<bool> {
    let mut changed = false;
    let key = game_id.to_string();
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
        let before = row_of(tx, &key, device)?;
        statement.execute(params![
            key,
            device,
            to_sql_int("playtime_totals.seconds", total.seconds)?,
            to_sql_int("playtime_totals.sessions", total.sessions)?,
            total.first_played.map(time_to_text),
            total.last_played.map(time_to_text),
        ])?;
        let after = row_of(tx, &key, device)?;
        if let Some(after) = after.filter(|after| before.as_ref() != Some(after)) {
            changed = true;
            if emit {
                playtime_op_in(tx, &key, device, &after)?;
            }
        }
    }
    Ok(changed)
}

fn row_of(tx: &Transaction<'_>, game: &str, device: &str) -> Result<Option<DevicePlaytime>> {
    tx.prepare("SELECT * FROM playtime_totals WHERE game_id = ?1 AND device_id = ?2")?
        .query_and_then(params![game, device], read_total)?
        .next()
        .transpose()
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
pub(crate) fn load_total(
    tx: &Transaction<'_>,
    game_id: Uuid,
    device_id: &str,
) -> Result<PlaytimeLedger> {
    let mut ledger = PlaytimeLedger::default();
    if let Some(total) = row_of(tx, &game_id.to_string(), device_id)? {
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
