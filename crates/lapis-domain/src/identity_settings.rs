//! The identity settings: who may see which of a user's devices, and what a relay may hand
//! over (`protocol/v1/lapis-identity.md` §10).

use serde::{Deserialize, Serialize};

use crate::{DocMeta, DocumentFormatError, Hlc};

/// What friends learn of the devices that are online.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceVisibility {
    /// The kind of device (its operating system) only.
    #[default]
    Type,
    /// The kind and the name of the device.
    Name,
    /// Nothing: no `devices` member in the presence.
    Hidden,
}

/// Which documents a relay may hand to someone who asks for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelaySettings {
    pub profile: bool,
    pub stats: bool,
}

impl Default for RelaySettings {
    fn default() -> Self {
        Self {
            profile: true,
            stats: true,
        }
    }
}

/// What the host reads and shows: the settings in force.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentitySettings {
    pub device_visibility: DeviceVisibility,
    pub relay: RelaySettings,
}

/// What the host passes to change them; a member left out keeps its value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentitySettingsInput {
    pub device_visibility: Option<DeviceVisibility>,
    pub relay: Option<RelaySettings>,
}

impl IdentitySettingsInput {
    /// `current` with this input applied.
    pub fn apply(&self, current: &IdentitySettings) -> IdentitySettings {
        IdentitySettings {
            device_visibility: self.device_visibility.unwrap_or(current.device_visibility),
            relay: self.relay.unwrap_or(current.relay),
        }
    }
}

/// The payload of an `identitySettings` envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentitySettingsPayload {
    pub version: String,
    pub issued_at_ms: i64,
    pub device_visibility: DeviceVisibility,
    pub relay: RelaySettings,
}

impl IdentitySettingsPayload {
    pub fn new(version: Hlc, issued_at_ms: i64, settings: &IdentitySettings) -> Self {
        Self {
            version: version.to_string(),
            issued_at_ms,
            device_visibility: settings.device_visibility,
            relay: settings.relay,
        }
    }

    pub fn meta(&self) -> DocMeta {
        DocMeta {
            version: self.version.clone(),
            issued_at_ms: self.issued_at_ms,
        }
    }

    /// The settings this document puts in force.
    pub fn settings(&self) -> IdentitySettings {
        IdentitySettings {
            device_visibility: self.device_visibility,
            relay: self.relay,
        }
    }

    /// The JSON bytes that are signed.
    pub fn to_payload(&self) -> Result<Vec<u8>, DocumentFormatError> {
        serde_json::to_vec(self).map_err(|_| DocumentFormatError::whole())
    }

    /// Reads a signed payload; the version must parse. Time rules are [`DocMeta::check`]'s.
    pub fn from_payload(bytes: &[u8]) -> Result<Self, DocumentFormatError> {
        let payload: Self =
            serde_json::from_slice(bytes).map_err(|_| DocumentFormatError::whole())?;
        payload
            .version
            .parse::<Hlc>()
            .map_err(|_| DocumentFormatError::at("/version"))?;
        Ok(payload)
    }
}

#[cfg(test)]
#[path = "identity_settings_tests.rs"]
mod tests;
