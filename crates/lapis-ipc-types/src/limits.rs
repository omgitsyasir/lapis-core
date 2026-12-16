//! The bounds of every message, and the checks of each params type.

use crate::params::{
    AchievementUnlockedParams, EmptyParams, HelloParams, PlatformParams, RichPresenceParams,
    StatsUpdatedParams, TakeSnapshotParams, UserIdentityParams,
};
use crate::validate::{Invalid, Validate, bounded};

/// Bytes of a `platform`: 1 to this many of `a-z`, `0-9` and `-`, after lower-casing.
pub const MAX_PLATFORM: usize = 32;
/// Bytes of a rich presence `status`.
pub const MAX_STATUS: usize = 256;
/// Rich presence `fields`.
pub const MAX_FIELDS: usize = 20;
pub const MAX_FIELD_KEY: usize = 64;
pub const MAX_FIELD_VALUE: usize = 256;
/// Bytes of a `displayName`.
pub const MAX_DISPLAY_NAME: usize = 256;
/// Bytes of an `appId`: 1 to this many of `A-Za-z0-9-_.`.
pub const MAX_APP_ID: usize = 64;
/// Entries of one `statsUpdated`.
pub const MAX_STATS: usize = 100;
/// Bytes of a stat name: 1 to this many.
pub const MAX_STAT_NAME: usize = 256;
/// Different stat names the engine keeps for one game and platform (`ipc.tooManyStats`).
pub const MAX_STAT_NAMES: usize = 10_000;
/// Bytes of a `takeSnapshot` label.
pub const MAX_LABEL: usize = 128;
/// `recent` entries of an `achievementSummary`.
pub const MAX_RECENT: usize = 10;
/// `inProgress` entries of an `achievementSummary`.
pub const MAX_IN_PROGRESS: usize = 100;

/// Bytes of a `syncStateChanged` `remote` and of a `conflictDetected` `conflictId`.
pub const MAX_SYNC_NAME: usize = 128;
/// Bytes of a stable error code.
pub const MAX_CODE: usize = 64;
/// The `state` of a `syncStateChanged`.
pub const SYNC_STATES: [&str; 4] = ["syncing", "synced", "error", "offline"];
/// The datasets a sync notice may name.
pub const SYNC_DATASETS: [&str; 6] = [
    "library",
    "playtime",
    "achievements",
    "history",
    "configProfiles",
    "saves",
];

/// A stable code: `[a-z0-9][a-z0-9._-]{0,63}`.
pub fn is_stable_code(code: &str) -> bool {
    let allowed =
        |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-');
    let first = code
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    first && code.len() <= MAX_CODE && code.bytes().all(allowed)
}

/// The platform lower-cased, or `None` when it is not 1 to 32 of `a-z`, `0-9` and `-`.
pub fn normalize_platform(platform: &str) -> Option<String> {
    let name = platform.to_ascii_lowercase();
    let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    let fits = (1..=MAX_PLATFORM).contains(&name.len()) && name.bytes().all(allowed);
    fits.then_some(name)
}

/// 1 to 64 of `A-Za-z0-9-_.`.
pub fn is_app_id(app_id: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
    (1..=MAX_APP_ID).contains(&app_id.len()) && app_id.bytes().all(allowed)
}

fn platform(platform: &mut String) -> Result<(), Invalid> {
    *platform = normalize_platform(platform)
        .ok_or(Invalid::new("platform", "is not 1 to 32 of a-z, 0-9 and -"))?;
    Ok(())
}

impl Validate for HelloParams {
    fn validate(&mut self) -> Result<(), Invalid> {
        Ok(())
    }
}

impl Validate for UserIdentityParams {
    fn validate(&mut self) -> Result<(), Invalid> {
        platform(&mut self.platform)?;
        bounded(
            "displayName",
            self.display_name.as_deref(),
            MAX_DISPLAY_NAME,
        )?;
        match self.app_id.as_deref() {
            Some(app_id) if !is_app_id(app_id) => {
                Err(Invalid::new("appId", "is not 1 to 64 of A-Za-z0-9-_."))
            }
            _ => Ok(()),
        }
    }
}

impl Validate for AchievementUnlockedParams {
    /// The engine checks `apiName`, `unlockedAt` and the counts itself.
    fn validate(&mut self) -> Result<(), Invalid> {
        platform(&mut self.platform)
    }
}

impl Validate for RichPresenceParams {
    fn validate(&mut self) -> Result<(), Invalid> {
        platform(&mut self.platform)?;
        bounded("status", self.status.as_deref(), MAX_STATUS)?;
        if self.fields.len() > MAX_FIELDS {
            return Err(Invalid::new("fields", "has too many entries"));
        }
        let fits = |(key, value): (&String, &String)| {
            key.len() <= MAX_FIELD_KEY && value.len() <= MAX_FIELD_VALUE
        };
        match self.fields.iter().all(fits) {
            true => Ok(()),
            false => Err(Invalid::new("fields", "has a key or value too long")),
        }
    }
}

impl Validate for PlatformParams {
    fn validate(&mut self) -> Result<(), Invalid> {
        platform(&mut self.platform)
    }
}

impl Validate for StatsUpdatedParams {
    /// A number is finite by being JSON; serde_json reads no other.
    fn validate(&mut self) -> Result<(), Invalid> {
        platform(&mut self.platform)?;
        if self.stats.len() > MAX_STATS {
            return Err(Invalid::new("stats", "has more than 100 entries"));
        }
        let fits = |name: &String| (1..=MAX_STAT_NAME).contains(&name.len());
        match self.stats.keys().all(fits) {
            true => Ok(()),
            false => Err(Invalid::new("stats", "has a name empty or over 256 bytes")),
        }
    }
}

impl Validate for TakeSnapshotParams {
    fn validate(&mut self) -> Result<(), Invalid> {
        bounded("label", self.label.as_deref(), MAX_LABEL)
    }
}

impl Validate for EmptyParams {
    fn validate(&mut self) -> Result<(), Invalid> {
        Ok(())
    }
}
