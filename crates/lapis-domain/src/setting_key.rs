//! Handles of settings keys, built only from the registry in `settings_keys.rs`.

use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;

use crate::settings_keys::{
    ALL_SETTINGS, DEVICE_ID_KEY, FixedSetting, HOST_LANGUAGE_KEY, IPC_ENDPOINT_KEY, PrefixSetting,
    SYNC_INTERVAL_KEY, SettingKind,
};

/// A settings key that the registry declares: a fixed key, or a prefix and its suffix.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SettingName {
    name: String,
    /// Where the suffix starts; the whole length for a fixed key.
    suffix_at: usize,
}

impl SettingName {
    /// The key of a fixed spec.
    pub fn of(spec: &FixedSetting) -> Self {
        Self {
            name: spec.name().to_owned(),
            suffix_at: spec.name().len(),
        }
    }

    /// The key of a prefix spec with `suffix` after the prefix.
    pub fn scoped(spec: &PrefixSetting, suffix: impl fmt::Display) -> Self {
        let prefix = spec.prefix();
        Self {
            name: format!("{prefix}{suffix}"),
            suffix_at: prefix.len(),
        }
    }

    /// A key read back from the store under `spec`: `None` unless it starts with the prefix.
    pub fn from_listed(spec: &PrefixSetting, key: &str) -> Option<Self> {
        key.strip_prefix(spec.prefix())
            .map(|suffix| Self::scoped(spec, suffix))
    }

    /// A key read back from the store, if some spec of the registry declares it.
    pub fn from_registry(key: &str) -> Option<Self> {
        ALL_SETTINGS.iter().find_map(|spec| match spec.kind() {
            SettingKind::Fixed => (spec.name() == key).then(|| Self {
                name: key.to_owned(),
                suffix_at: key.len(),
            }),
            SettingKind::Prefix => key.starts_with(spec.name()).then(|| Self {
                name: key.to_owned(),
                suffix_at: spec.name().len(),
            }),
        })
    }

    pub fn as_str(&self) -> &str {
        &self.name
    }

    /// The text after the prefix; empty for a fixed key.
    pub fn suffix(&self) -> &str {
        self.name.get(self.suffix_at..).unwrap_or_default()
    }
}

impl fmt::Display for SettingName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

impl AsRef<SettingName> for SettingName {
    fn as_ref(&self) -> &SettingName {
        self
    }
}

/// A [`SettingName`] whose value is a `T`, stored as JSON.
pub struct SettingKey<T> {
    name: SettingName,
    value: PhantomData<fn() -> T>,
}

impl<T> SettingKey<T> {
    pub fn fixed(spec: &FixedSetting) -> Self {
        Self::named(SettingName::of(spec))
    }

    pub fn scoped(spec: &PrefixSetting, suffix: impl fmt::Display) -> Self {
        Self::named(SettingName::scoped(spec, suffix))
    }

    fn named(name: SettingName) -> Self {
        Self {
            name,
            value: PhantomData,
        }
    }

    pub fn name(&self) -> &SettingName {
        &self.name
    }

    pub fn into_name(self) -> SettingName {
        self.name
    }
}

impl<T> Clone for SettingKey<T> {
    fn clone(&self) -> Self {
        Self::named(self.name.clone())
    }
}

impl<T> PartialEq for SettingKey<T> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl<T> Eq for SettingKey<T> {}

impl<T> fmt::Debug for SettingKey<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SettingKey").field(&self.name.name).finish()
    }
}

impl<T> Deref for SettingKey<T> {
    type Target = SettingName;

    fn deref(&self) -> &SettingName {
        &self.name
    }
}

impl<T> AsRef<SettingName> for SettingKey<T> {
    fn as_ref(&self) -> &SettingName {
        &self.name
    }
}

/// `engine.deviceId`.
pub fn device_id_key() -> SettingKey<String> {
    SettingKey::fixed(&DEVICE_ID_KEY)
}

/// `engine.ipcEndpoint`.
pub fn ipc_endpoint_key() -> SettingKey<String> {
    SettingKey::fixed(&IPC_ENDPOINT_KEY)
}

/// `host.language`: a BCP 47 tag.
pub fn host_language_key() -> SettingKey<String> {
    SettingKey::fixed(&HOST_LANGUAGE_KEY)
}

/// `sync.intervalMinutes`.
pub fn sync_interval_key() -> SettingKey<u32> {
    SettingKey::fixed(&SYNC_INTERVAL_KEY)
}

/// The minutes between periodic syncs when the setting is absent or out of range.
pub const DEFAULT_SYNC_INTERVAL_MINUTES: u32 = 15;

/// The stored `sync.intervalMinutes`, or the default when there is none or it is outside
/// 1 to 1440.
pub fn sync_interval_minutes(stored: Option<u32>) -> u32 {
    stored
        .filter(|minutes| (1..=1440).contains(minutes))
        .unwrap_or(DEFAULT_SYNC_INTERVAL_MINUTES)
}

#[cfg(test)]
#[path = "setting_key_tests.rs"]
mod tests;
