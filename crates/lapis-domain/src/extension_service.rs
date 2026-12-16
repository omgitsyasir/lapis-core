//! The `service` section of a manifest of kind `Service` (`protocol/v1/lapis-sync.md` §7).

use serde::{Deserialize, Serialize};

use crate::{CoreError, ExtensionKind, ExtensionManifest};

/// The longest event name, in bytes.
const MAX_EVENT_NAME: usize = 64;

/// The engine events a `Service` can list in `service.events`, in contract order.
/// Since 0.1.0-beta.10.
pub const SERVICE_EVENTS: [&str; 9] = [
    "runStarted",
    "runEnded",
    "runPidsChanged",
    "runAttributesChanged",
    "richPresence",
    "achievementUnlocked",
    "statsUpdated",
    "gameChanged",
    "gameExtensionSettingsChanged",
];

/// Whether `name` is one of [`SERVICE_EVENTS`].
pub fn is_known_service_event(name: &str) -> bool {
    SERVICE_EVENTS.contains(&name)
}

/// When the engine starts a `Service`'s process.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServiceStart {
    /// When the engine opens (and when the extension is enabled).
    #[default]
    Open,
    /// At the first `extension_call`.
    Demand,
}

/// What a `Service` extension says about its process.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceManifest {
    /// When its process starts; absent for [`ServiceStart::Open`].
    #[serde(default)]
    pub start: ServiceStart,
    /// Names of engine events it wants to hear of. Since 0.1.0-beta.10 the names in
    /// [`SERVICE_EVENTS`] are delivered (with the `library` permission); names the engine does
    /// not know stay allowed and are ignored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<String>,
}

impl ServiceManifest {
    /// Why this section can't be used, for people.
    pub(crate) fn problem(&self) -> Option<String> {
        self.events
            .iter()
            .find(|name| !is_event_name(name))
            .map(|name| {
                format!(
                    "service.events: '{}' is not a valid event name",
                    shown(name)
                )
            })
    }
}

/// `^[a-z][A-Za-z0-9.]{0,63}$`.
fn is_event_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && name.len() <= MAX_EVENT_NAME
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'.')
}

/// A name cut for a message, without control characters.
fn shown(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control())
        .take(MAX_EVENT_NAME)
        .collect()
}

impl ExtensionManifest {
    /// When the process of a `Service` starts; `None` for any other kind.
    pub fn service_start(&self) -> Option<ServiceStart> {
        (self.kind == ExtensionKind::Service)
            .then(|| self.service.as_ref().map(|s| s.start).unwrap_or_default())
    }

    /// The `service.events` names of a `Service`; empty for any other kind.
    pub fn service_events(&self) -> Vec<String> {
        match (&self.service, self.kind) {
            (Some(section), ExtensionKind::Service) => section.events.clone(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn check_service(&self) -> Result<(), CoreError> {
        let fail = |reason: &str| Err(CoreError::InvalidManifest(reason.into()));
        if self.kind != ExtensionKind::Service {
            return match self.service {
                Some(_) => fail("service is only for kind Service"),
                None => Ok(()),
            };
        }
        if self.schema_version < 2 {
            return fail("kind Service needs schema version 2");
        }
        if self.entry_points.is_empty() {
            return fail("kind Service needs an entry point");
        }
        match self.service.as_ref().and_then(ServiceManifest::problem) {
            Some(reason) => Err(CoreError::InvalidManifest(reason)),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "extension_service_tests.rs"]
mod tests;
