//! The persisted hybrid logical clock (`protocol/v1/lapis-sync.md` §2.2). It lives in
//! `sync_clock` and moves in the same transaction as the op that uses it, so a clock is never
//! handed out twice, across restarts or a wall clock that went backwards.

use chrono::Utc;
use lapis_domain::{HLC_MAX_COUNTER, Hlc};
use rusqlite::{Transaction, params};

use crate::{Result, Store, StoreError};

fn now_ms() -> u64 {
    u64::try_from(Utc::now().timestamp_millis()).unwrap_or(0)
}

/// The stored clock and the op device.
fn load(tx: &Transaction<'_>) -> Result<(Hlc, Option<String>)> {
    let (wall, counter, device): (i64, i64, Option<String>) = tx.query_row(
        "SELECT wall, counter, device_id FROM sync_clock WHERE id = 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let wall = u64::try_from(wall).map_err(|_| StoreError::corrupt("sync_clock.wall", wall))?;
    let counter = u32::try_from(counter)
        .ok()
        .filter(|c| *c <= HLC_MAX_COUNTER)
        .ok_or_else(|| StoreError::corrupt("sync_clock.counter", counter))?;
    Ok((Hlc::new(wall, counter), device))
}

fn save(tx: &Transaction<'_>, clock: Hlc) -> Result<()> {
    let wall = i64::try_from(clock.wall)
        .map_err(|_| StoreError::corrupt("sync_clock.wall", clock.wall))?;
    tx.execute(
        "UPDATE sync_clock SET wall = ?1, counter = ?2 WHERE id = 1",
        params![wall, clock.counter],
    )?;
    Ok(())
}

/// The device this store's ops are written as.
pub(crate) fn device_in(tx: &Transaction<'_>) -> Result<String> {
    load(tx)?
        .1
        .ok_or_else(|| StoreError::corrupt("sync_clock.device_id", "NULL"))
}

/// Whether `device` is the one this store writes ops as.
pub(crate) fn is_own_device(tx: &Transaction<'_>, device: &str) -> Result<bool> {
    Ok(load(tx)?.1.as_deref() == Some(device))
}

/// The clock for a new local op, persisted, with the op device.
pub(crate) fn tick_in(tx: &Transaction<'_>) -> Result<(Hlc, String)> {
    let (clock, device) = load(tx)?;
    let device = device.ok_or_else(|| StoreError::corrupt("sync_clock.device_id", "NULL"))?;
    let next = clock.tick(now_ms())?;
    save(tx, next)?;
    Ok((next, device))
}

/// Takes in a received op's clock and persists the result. True when it was held back for
/// being too far ahead.
pub(crate) fn observe_in(tx: &Transaction<'_>, remote: Hlc) -> Result<bool> {
    let (clock, _) = load(tx)?;
    let received = clock.receive(remote, now_ms())?;
    save(tx, received.clock)?;
    Ok(received.skewed)
}

impl Store {
    /// The clock as last persisted: no op has a greater one from this device.
    pub fn clock(&self) -> Result<Hlc> {
        self.read(|tx| Ok(load(tx)?.0))
    }

    /// The device id this store writes ops as: `engine.deviceId`, or the id the store was
    /// opened with.
    pub fn op_device_id(&self) -> Result<String> {
        self.read(device_in)
    }
}

#[cfg(test)]
#[path = "op_clock_tests.rs"]
mod tests;
