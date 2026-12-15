use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// One run of a game on one device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaySession {
    pub id: Uuid,
    pub game_id: Uuid,
    pub device_id: String,
    pub started_at: DateTime<Utc>,
    /// `None` while running. An abandoned session (nothing says how long the game ran) has
    /// `ended_at == started_at` and is never counted.
    pub ended_at: Option<DateTime<Utc>>,
    /// The game's process, while it is known.
    #[serde(default)]
    pub pid: Option<u32>,
    /// Marks when that process started, which tells it from a later one reusing the PID.
    /// Opaque: only compare for equality, as what it counts differs between platforms.
    #[serde(default)]
    pub process_started: Option<u64>,
    /// When an engine last saw the game running.
    #[serde(default)]
    pub last_seen: Option<DateTime<Utc>>,
    /// Nobody saw it end, so `ended_at` is a best guess.
    #[serde(default)]
    pub estimated: bool,
    /// The game's id on the platform it told the engine over IPC (`userIdentity.appId`).
    #[serde(default)]
    pub app_id: Option<String>,
}

/// What one device has played. Only that device ever increases it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DevicePlaytime {
    pub seconds: u64,
    pub sessions: u64,
    pub first_played: Option<DateTime<Utc>>,
    pub last_played: Option<DateTime<Utc>>,
}

impl DevicePlaytime {
    fn merge(&mut self, other: &Self) {
        self.seconds = self.seconds.max(other.seconds);
        self.sessions = self.sessions.max(other.sessions);
        self.first_played = earliest(self.first_played, other.first_played);
        self.last_played = self.last_played.max(other.last_played);
    }
}

/// Playtime as per-device totals (a grow-only counter): merging two copies in any order, any
/// number of times, gives the same result, so synced devices never conflict or double count.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlaytimeLedger {
    pub devices: BTreeMap<String, DevicePlaytime>,
}

impl PlaytimeLedger {
    /// Adds a finished session to this device's total.
    pub fn record_session(&mut self, device_id: &str, started_at: DateTime<Utc>, seconds: u64) {
        let entry = self.devices.entry(device_id.to_owned()).or_default();
        entry.seconds = entry.seconds.saturating_add(seconds);
        entry.sessions = entry.sessions.saturating_add(1);
        entry.first_played = earliest(entry.first_played, Some(started_at));
        entry.last_played = entry.last_played.max(Some(started_at));
    }

    pub fn merge(&mut self, other: &Self) {
        for (device, theirs) in &other.devices {
            self.devices
                .entry(device.clone())
                .or_default()
                .merge(theirs);
        }
    }

    pub fn total_seconds(&self) -> u64 {
        self.devices
            .values()
            .fold(0, |sum, d| sum.saturating_add(d.seconds))
    }

    pub fn session_count(&self) -> u64 {
        self.devices
            .values()
            .fold(0, |sum, d| sum.saturating_add(d.sessions))
    }

    pub fn last_played(&self) -> Option<DateTime<Utc>> {
        self.devices.values().filter_map(|d| d.last_played).max()
    }
}

fn earliest(a: Option<DateTime<Utc>>, b: Option<DateTime<Utc>>) -> Option<DateTime<Utc>> {
    a.into_iter().chain(b).min()
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn at(day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, day, 0, 0, 0).unwrap()
    }

    fn ledger(sessions: &[(&str, u32, u64)]) -> PlaytimeLedger {
        let mut ledger = PlaytimeLedger::default();
        for &(device, day, seconds) in sessions {
            ledger.record_session(device, at(day), seconds);
        }
        ledger
    }

    fn merged(a: &PlaytimeLedger, b: &PlaytimeLedger) -> PlaytimeLedger {
        let mut result = a.clone();
        result.merge(b);
        result
    }

    #[test]
    fn merging_is_commutative_associative_and_idempotent() {
        let a = ledger(&[("pc", 1, 100)]);
        let b = ledger(&[("pc", 1, 100), ("pc", 3, 50), ("deck", 2, 10)]);
        let c = ledger(&[("tv", 4, 5)]);

        assert_eq!(merged(&a, &b), merged(&b, &a));
        assert_eq!(merged(&merged(&a, &b), &c), merged(&a, &merged(&b, &c)));
        assert_eq!(merged(&a, &a), a);

        let all = merged(&merged(&a, &b), &c);
        assert_eq!(all.total_seconds(), 165);
        assert_eq!(all.session_count(), 4);
        assert_eq!(all.last_played(), Some(at(4)));
        assert_eq!(all.devices["pc"].first_played, Some(at(1)));
    }
}
