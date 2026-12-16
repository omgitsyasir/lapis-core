//! The devices that share this library (`protocol/v1/lapis-sync.md` §3.7, §5.1).

use std::sync::Arc;

use chrono::{Duration, Utc};
use lapis_domain::{DeviceValue, MAX_DEVICE_NAME_BYTES};
use lapis_store::{DeviceRow, Store};

use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::sync_save_dto::DeviceDto;
use crate::sync_work::PassFail;
use crate::{EngineError, EngineEvent, LapisEngine, Result};

/// The operating system as a device record names it.
pub(crate) fn own_os() -> &'static str {
    // `windows`, `linux`, `macos`; another system is named as Rust names it.
    std::env::consts::OS
}

/// What the host calls itself, when it says.
fn host_name() -> Option<String> {
    let name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()?;
    let name = name.trim();
    let usable = !name.is_empty()
        && name.len() <= MAX_DEVICE_NAME_BYTES
        && !name.chars().any(char::is_control);
    usable.then(|| name.to_owned())
}

/// Writes this device's record at open: the host's name the first time, the operating system
/// always. Whatever fails is left for the next open.
pub(crate) fn ensure_own_device(store: &Store) {
    let own = store.device_id().unwrap_or_default();
    let has_record = store.devices().map_or(true, |rows| {
        rows.iter()
            .any(|row| row.device_id == own && row.value.is_some())
    });
    let name = if has_record { None } else { host_name() };
    let _ = store.write_own_device(name.as_deref(), own_os(), None);
}

fn dto(row: DeviceRow, own: &str) -> Option<DeviceDto> {
    let is_this_device = row.device_id == own;
    let value = match row.value {
        Some(value) => value,
        None if is_this_device => DeviceValue {
            name: format!(
                "Device {}",
                row.device_id.chars().take(8).collect::<String>()
            ),
            os: own_os().to_owned(),
            last_sync_at: None,
            extra: Default::default(),
        },
        None => return None,
    };
    Some(DeviceDto {
        device_id: row.device_id,
        name: value.name,
        os: value.os,
        is_this_device,
        last_seen_at: row.last_seen,
        last_sync_at: value.last_sync_at,
        via: row.via,
    })
}

/// Live device records, this device first.
pub(crate) fn device_dtos(store: &Store) -> Result<Vec<DeviceDto>> {
    let own = store.device_id()?;
    let rows = store.devices()?;
    let mut devices: Vec<DeviceDto> = rows.into_iter().filter_map(|row| dto(row, &own)).collect();
    if !devices.iter().any(|d| d.is_this_device) {
        let row = DeviceRow {
            device_id: own.clone(),
            value: None,
            last_seen: None,
            via: Vec::new(),
        };
        devices.extend(dto(row, &own));
    }
    devices.sort_by_key(|d| !d.is_this_device);
    Ok(devices)
}

/// Rewrites this device's `lastSyncAt` unless it is newer than `every`.
pub(crate) async fn write_last_sync(
    inner: &Arc<Inner>,
    every: Duration,
) -> std::result::Result<(), PassFail> {
    let wrote = blocking(inner, move |inner| {
        let own = inner.store.device_id()?;
        let rows = inner.store.devices()?;
        let last = rows
            .iter()
            .find(|row| row.device_id == own)
            .and_then(|row| row.value.as_ref())
            .and_then(|value| value.last_sync_at);
        let now = Utc::now();
        if last.is_some_and(|at| now - at < every) {
            return Ok(false);
        }
        Ok(inner.store.write_own_device(None, own_os(), Some(now))?)
    })
    .await?;
    if wrote {
        inner.publish(EngineEvent::DevicesChanged);
    }
    Ok(())
}

impl LapisEngine {
    /// The devices with a live record, this one first.
    pub async fn devices(&self) -> Result<Vec<DeviceDto>> {
        self.blocking(|inner| device_dtos(&inner.store)).await
    }

    /// Names this device; the name travels to every other device.
    pub async fn set_device_name(&self, name: &str) -> Result<()> {
        let name = name.trim().to_owned();
        if name.is_empty() || name.len() > MAX_DEVICE_NAME_BYTES {
            let reason = format!("a device name is 1 to {MAX_DEVICE_NAME_BYTES} bytes");
            return Err(EngineError::invalid_device_name(&reason));
        }
        if name.chars().any(char::is_control) {
            return Err(EngineError::invalid_device_name(
                "a device name has no control characters",
            ));
        }
        self.blocking(move |inner| {
            if inner.store.write_own_device(Some(&name), own_os(), None)? {
                inner.publish(EngineEvent::DevicesChanged);
            }
            Ok(())
        })
        .await
    }

    /// Hides another device's record; its data stays, and it shows again if it writes its
    /// record again.
    pub async fn forget_device(&self, device_id: &str) -> Result<()> {
        let device_id = device_id.to_owned();
        self.blocking(move |inner| {
            if inner.store.forget_device(&device_id)? {
                inner.publish(EngineEvent::DevicesChanged);
            }
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
#[path = "sync_devices_tests.rs"]
mod tests;
