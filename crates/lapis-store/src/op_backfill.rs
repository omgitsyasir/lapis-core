//! The first open of a database that has values but no ops: every synced value is written as
//! an op, so a first sync sends the whole library. One transaction with the flag, so a crash
//! runs it again whole, and the flag makes a later open add nothing.

use std::collections::BTreeMap;

use rusqlite::Transaction;
use uuid::Uuid;

use crate::Result;
use crate::achievements::{definitions_in, progress_of_device};
use crate::extension_configs::config_ops_in;
use crate::op_clock::device_in;
use crate::op_emit::{
    achievement_op_in, definitions_op_in, playtime_op_in, record_ops_in, record_value,
    session_op_in, synced_definitions,
};
use crate::playtime_rows::load_ledgers;

pub(crate) fn run_if_pending(tx: &Transaction<'_>) -> Result<()> {
    let done: bool = tx.query_row(
        "SELECT backfilled FROM sync_clock WHERE id = 1",
        [],
        |row| row.get(0),
    )?;
    config_ops_in(tx)?;
    if done {
        return Ok(());
    }
    let device = device_in(tx)?;
    games(tx)?;
    playtime(tx, &device)?;
    achievements(tx, &device)?;
    sessions(tx, &device)?;
    tx.execute("UPDATE sync_clock SET backfilled = 1 WHERE id = 1", [])?;
    Ok(())
}

fn games(tx: &Transaction<'_>) -> Result<()> {
    let rows: Vec<(String, String)> = tx
        .prepare("SELECT id, document FROM game_records ORDER BY id")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, document) in rows {
        record_ops_in(tx, &id, None, &record_value(&document)?)?;
    }
    Ok(())
}

fn playtime(tx: &Transaction<'_>, device: &str) -> Result<()> {
    let ledgers: BTreeMap<Uuid, _> = load_ledgers(tx, None)?.into_iter().collect();
    for (game, ledger) in ledgers {
        if let Some(total) = ledger.devices.get(device) {
            playtime_op_in(tx, &game.to_string(), device, total)?;
        }
    }
    Ok(())
}

fn achievements(tx: &Transaction<'_>, device: &str) -> Result<()> {
    let games: Vec<String> = tx
        .prepare("SELECT DISTINCT game_id FROM achievements ORDER BY game_id")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for game in &games {
        let definitions = synced_definitions(&definitions_in(tx, game)?)?;
        definitions_op_in(tx, game, &definitions)?;
    }
    for (game, api_name, progress) in progress_of_device(tx, device)? {
        achievement_op_in(tx, &game, &api_name, device, &progress)?;
    }
    Ok(())
}

fn sessions(tx: &Transaction<'_>, device: &str) -> Result<()> {
    let ids: Vec<String> = tx
        .prepare(
            "SELECT id FROM play_sessions
             WHERE device_id = ?1 AND ended_at IS NOT NULL ORDER BY started_at, id",
        )?
        .query_map([device], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in ids {
        session_op_in(tx, &id)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "op_backfill_tests.rs"]
mod tests;
