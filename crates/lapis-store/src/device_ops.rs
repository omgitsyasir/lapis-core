//! The devices of the library (`protocol/v1/lapis-sync.md` §3.8): each writes a `device` op
//! describing itself; any device may tombstone another's record to forget it.

use chrono::{DateTime, Utc};
use lapis_domain::{DeviceValue, OpChange, OpKind};
use rusqlite::{Transaction, params};

use crate::merge_lww::{candidates_in, winner};
use crate::op_clock::device_in;
use crate::op_log::append_local_in;
use crate::{Result, Store, StoreError};

/// A device, as far as this one knows.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceRow {
    pub device_id: String,
    /// What it calls itself; `None` when forgotten, or when it never wrote a record.
    pub value: Option<DeviceValue>,
    /// When the newest op held here from it was written.
    pub last_seen: Option<DateTime<Utc>>,
    /// The instances its ops came through.
    pub via: Vec<String>,
}

/// The newest valid record of `id`: a value, a tombstone (`Some(None)`), or none at all.
fn record_in(tx: &Transaction<'_>, id: &str) -> Result<Option<Option<DeviceValue>>> {
    let mut candidates = candidates_in(tx, OpKind::Device, id)?;
    candidates.retain(|c| {
        c.value()
            .is_none_or(|v| serde_json::from_value::<DeviceValue>(v.clone()).is_ok())
    });
    Ok(winner(&candidates).map(|c| {
        c.value()
            .and_then(|v| serde_json::from_value::<DeviceValue>(v.clone()).ok())
    }))
}

fn last_seen_in(tx: &Transaction<'_>, id: &str) -> Result<Option<DateTime<Utc>>> {
    let newest: Option<String> = tx.query_row(
        "SELECT max(hlc) FROM sync_ops WHERE device_id = ?1",
        [id],
        |row| row.get(0),
    )?;
    let wall = newest
        .and_then(|text| text.parse::<lapis_domain::Hlc>().ok())
        .and_then(|hlc| i64::try_from(hlc.wall).ok());
    Ok(wall.and_then(DateTime::from_timestamp_millis))
}

impl Store {
    /// Every device with a record or an op here: this one first, then by name.
    pub fn devices(&self) -> Result<Vec<DeviceRow>> {
        self.read(|tx| {
            let own = device_in(tx)?;
            let mut ids: Vec<String> = tx
                .prepare(
                    "SELECT device_id FROM sync_ops UNION SELECT entity FROM sync_ops
                     WHERE kind = 'device'",
                )?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            if !ids.contains(&own) {
                ids.push(own.clone());
            }
            let mut rows = Vec::new();
            for id in ids {
                let via = tx
                    .prepare(
                        "SELECT DISTINCT remote_id FROM sync_ops
                         WHERE device_id = ?1 AND remote_id IS NOT NULL ORDER BY remote_id",
                    )?
                    .query_map([&id], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                rows.push(DeviceRow {
                    value: record_in(tx, &id)?.flatten(),
                    last_seen: last_seen_in(tx, &id)?,
                    via,
                    device_id: id,
                });
            }
            let name = |row: &DeviceRow| {
                row.value
                    .as_ref()
                    .map_or_else(String::new, |v| v.name.to_lowercase())
            };
            rows.sort_by_cached_key(|row| (row.device_id != own, name(row), row.device_id.clone()));
            Ok(rows)
        })
    }

    /// Writes this device's record: `name` (kept when `None`, else a default for a first
    /// record), `os`, and `last_sync_at` (kept when `None`); other members are kept. Appends
    /// an op only when something changed, and says whether it did.
    pub fn write_own_device(
        &self,
        name: Option<&str>,
        os: &str,
        last_sync_at: Option<DateTime<Utc>>,
    ) -> Result<bool> {
        self.write(|tx| {
            let own = device_in(tx)?;
            let old = record_in(tx, &own)?.flatten();
            let mut value = old.clone().unwrap_or_else(|| DeviceValue {
                name: format!("Device {}", own.chars().take(8).collect::<String>()),
                os: os.to_owned(),
                last_sync_at: None,
                extra: Default::default(),
            });
            if let Some(name) = name {
                value.name = name.trim().to_owned();
            }
            value.os = os.to_owned();
            value.last_sync_at = last_sync_at.or(value.last_sync_at);
            if old.as_ref() == Some(&value) {
                return Ok(false);
            }
            value
                .check()
                .map_err(|reason| lapis_domain::OpError::Invalid { reason })?;
            let change = OpChange::Set(serde_json::to_value(&value)?);
            append_local_in(tx, OpKind::Device, &own, "", change)?;
            Ok(true)
        })
    }

    /// Tombstones another device's record. False when it is already forgotten or was never
    /// seen. The device comes back by writing its record again.
    pub fn forget_device(&self, id: &str) -> Result<bool> {
        self.write(|tx| {
            if id == device_in(tx)? {
                return Err(StoreError::ThisDevice);
            }
            let known: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM sync_ops WHERE device_id = ?1
                     OR (kind = 'device' AND entity = ?1))",
                params![id],
                |row| row.get(0),
            )?;
            if !known || record_in(tx, id)? == Some(None) {
                return Ok(false);
            }
            append_local_in(tx, OpKind::Device, id, "", OpChange::Tombstone)?;
            Ok(true)
        })
    }
}

#[cfg(test)]
#[path = "device_ops_tests.rs"]
mod tests;
