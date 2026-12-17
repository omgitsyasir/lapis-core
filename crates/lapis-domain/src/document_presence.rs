//! The merged presence of a user and how own devices merge into it
//! (`protocol/v1/lapis-identity.md` §9.2).

use serde::{Deserialize, Serialize};

use crate::{DeviceVisibility, DocMeta, DocumentFormatError, Hlc};

/// The most device entries a presence carries.
pub const MAX_PRESENCE_DEVICES: usize = 32;
/// The longest device type, device name or game name in a presence, in bytes.
pub const MAX_PRESENCE_TEXT_BYTES: usize = 128;
/// How long an own-device state counts after it was issued: the 15-minute timer and 5 minutes.
pub const OWN_PRESENCE_TTL_MS: i64 = 20 * 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PresenceState {
    Online,
    InGame,
}

/// A game by its canonical id, never a local id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRef {
    pub canonical_id: String,
    pub name: String,
}

/// One online device, without its id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceEntry {
    /// The operating system, with visibility `type` or `name`.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub device_type: Option<String>,
    /// The device's name, with visibility `name` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub state: PresenceState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<GameRef>,
}

/// The payload of a `presence` envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresencePayload {
    pub version: String,
    pub issued_at_ms: i64,
    pub state: PresenceState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<GameRef>,
    pub last_seen_ms: i64,
    /// Absent with visibility `hidden`, so friends never learn how many devices are online.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devices: Option<Vec<DeviceEntry>>,
}

fn game_ok(game: &GameRef) -> bool {
    !game.canonical_id.is_empty()
        && game.canonical_id.len() <= MAX_PRESENCE_TEXT_BYTES
        && game.name.len() <= MAX_PRESENCE_TEXT_BYTES
}

impl PresencePayload {
    pub fn meta(&self) -> DocMeta {
        DocMeta {
            version: self.version.clone(),
            issued_at_ms: self.issued_at_ms,
        }
    }

    /// Every member at fault, as JSON Pointers.
    pub fn check(&self) -> Result<(), DocumentFormatError> {
        let mut paths = Vec::new();
        if self.version.parse::<Hlc>().is_err() {
            paths.push("/version".to_owned());
        }
        if self.game.as_ref().is_some_and(|g| !game_ok(g)) {
            paths.push("/game".to_owned());
        }
        if let Some(devices) = &self.devices {
            if devices.len() > MAX_PRESENCE_DEVICES {
                paths.push("/devices".to_owned());
            }
            for (i, device) in devices.iter().enumerate().take(MAX_PRESENCE_DEVICES) {
                let long = |text: &Option<String>| {
                    text.as_ref()
                        .is_some_and(|t| t.len() > MAX_PRESENCE_TEXT_BYTES)
                };
                if long(&device.device_type) {
                    paths.push(format!("/devices/{i}/type"));
                }
                if long(&device.name) {
                    paths.push(format!("/devices/{i}/name"));
                }
                if device.game.as_ref().is_some_and(|g| !game_ok(g)) {
                    paths.push(format!("/devices/{i}/game"));
                }
            }
        }
        if paths.is_empty() {
            Ok(())
        } else {
            Err(DocumentFormatError::Invalid { paths })
        }
    }

    pub fn to_payload(&self) -> Result<Vec<u8>, DocumentFormatError> {
        serde_json::to_vec(self).map_err(|_| DocumentFormatError::whole())
    }

    pub fn from_payload(bytes: &[u8]) -> Result<Self, DocumentFormatError> {
        let payload: Self =
            serde_json::from_slice(bytes).map_err(|_| DocumentFormatError::whole())?;
        payload.check()?;
        Ok(payload)
    }
}

/// What one own device says of itself: its entry of the own-device table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnDeviceState {
    pub device_id: String,
    pub os: String,
    pub name: String,
    pub state: PresenceState,
    pub game: Option<GameRef>,
    pub run_started_ms: Option<i64>,
    /// The run is private: it counts as `online` with no game.
    pub private: bool,
    /// When the state was issued; an entry older than [`OWN_PRESENCE_TTL_MS`] is ignored.
    pub issued_at_ms: i64,
}

impl OwnDeviceState {
    /// The game a viewer may see: none for a private run or a state of `online`.
    fn public_game(&self) -> Option<&GameRef> {
        match (self.state, self.private) {
            (PresenceState::InGame, false) => self.game.as_ref(),
            _ => None,
        }
    }
}

/// The result of [`merge_presence`]: what the presence document says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedPresence {
    pub state: PresenceState,
    pub game: Option<GameRef>,
    pub devices: Option<Vec<DeviceEntry>>,
}

/// Merges this device (online by being open) with the live states of the others: `online`, or
/// `inGame` with the game of the run that started last; a private run is `online` with no game,
/// in the state and in its entry. `devices` is absent with visibility `hidden`, and else holds
/// one entry per online device, without ids, at most [`MAX_PRESENCE_DEVICES`].
pub fn merge_presence(
    own: &OwnDeviceState,
    others: &[OwnDeviceState],
    visibility: DeviceVisibility,
    now_ms: i64,
) -> MergedPresence {
    let live = others
        .iter()
        .filter(|d| d.device_id != own.device_id)
        .filter(|d| now_ms.saturating_sub(d.issued_at_ms) <= OWN_PRESENCE_TTL_MS);
    let mut all: Vec<&OwnDeviceState> = std::iter::once(own).chain(live).collect();
    all.sort_by(|a, b| a.device_id.cmp(&b.device_id));
    let newest_run = all
        .iter()
        .filter(|d| d.public_game().is_some())
        .max_by_key(|d| (d.run_started_ms.unwrap_or(i64::MIN), &d.device_id));
    let game = newest_run.and_then(|d| d.public_game().cloned());
    let state = if game.is_some() {
        PresenceState::InGame
    } else {
        PresenceState::Online
    };
    let devices = (visibility != DeviceVisibility::Hidden).then(|| {
        all.iter()
            .take(MAX_PRESENCE_DEVICES)
            .map(|d| DeviceEntry {
                device_type: Some(d.os.clone()),
                name: (visibility == DeviceVisibility::Name).then(|| d.name.clone()),
                state: if d.public_game().is_some() {
                    PresenceState::InGame
                } else {
                    PresenceState::Online
                },
                game: d.public_game().cloned(),
            })
            .collect()
    });
    MergedPresence {
        state,
        game,
        devices,
    }
}

impl MergedPresence {
    /// The payload at `version`, last seen `now_ms`.
    pub fn into_payload(self, version: Hlc, now_ms: i64) -> PresencePayload {
        PresencePayload {
            version: version.to_string(),
            issued_at_ms: now_ms,
            state: self.state,
            game: self.game,
            last_seen_ms: now_ms,
            devices: self.devices,
        }
    }
}

#[cfg(test)]
#[path = "document_presence_tests.rs"]
mod tests;
