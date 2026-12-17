//! What the host has been told of the own documents, so that each thing that lands is
//! reported once. Since 0.1.0-beta.11.

use std::sync::PoisonError;

use super::Documents;

/// The newest own documents the host was told about, by version (an HLC text, so the greater
/// string is the newer one), and the avatar whose bytes it was told arrived.
#[derive(Debug, Default)]
pub(super) struct Reported {
    profile: Option<String>,
    settings: Option<String>,
    avatar: Option<String>,
}

fn newer(version: &str, held: Option<&str>) -> bool {
    held.is_none_or(|held| version > held)
}

impl Documents {
    /// Records a profile version this device wrote itself, so that its own write is not
    /// reported as one that landed.
    pub(crate) fn note_profile(&self, version: &str) {
        let mut held = self.reported.lock().unwrap_or_else(PoisonError::into_inner);
        if newer(version, held.profile.as_deref()) {
            held.profile = Some(version.to_owned());
        }
    }

    pub(crate) fn note_settings(&self, version: &str) {
        let mut held = self.reported.lock().unwrap_or_else(PoisonError::into_inner);
        if newer(version, held.settings.as_deref()) {
            held.settings = Some(version.to_owned());
        }
    }

    /// Records the newest own profile and settings versions that verify; true when either is
    /// newer than what was reported before (a merge brought it).
    pub(crate) fn landed(&self, profile: Option<&str>, settings: Option<&str>) -> bool {
        let mut held = self.reported.lock().unwrap_or_else(PoisonError::into_inner);
        let mut news = false;
        if let Some(version) = profile.filter(|v| newer(v, held.profile.as_deref())) {
            held.profile = Some(version.to_owned());
            news = true;
        }
        if let Some(version) = settings.filter(|v| newer(v, held.settings.as_deref())) {
            held.settings = Some(version.to_owned());
            news = true;
        }
        news
    }

    /// Records that the avatar `hash` is held locally; true when that is news.
    pub(crate) fn note_avatar(&self, hash: &str) -> bool {
        let mut held = self.reported.lock().unwrap_or_else(PoisonError::into_inner);
        let news = held.avatar.as_deref() != Some(hash);
        if news {
            held.avatar = Some(hash.to_owned());
        }
        news
    }
}
