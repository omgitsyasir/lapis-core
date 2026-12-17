//! `identity_settings` and `set_identity_settings` (`docs/reference/engine/documents.md`).
//! The settings are a signed `identitySettings` op, so that they sync and a device with an
//! older value cannot overwrite a newer one. Since 0.1.0-beta.11.

use lapis_domain::{
    IdentitySettings, IdentitySettingsInput, IdentitySettingsPayload, KIND_IDENTITY_SETTINGS,
    OpKind, check_payload_size,
};

use super::codes::DocumentError;
use super::own_profile::{load_own, load_settings, load_settings_doc, publish_profile};
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::user_identity::api::{require_ready, set_op};
use crate::user_identity::keys::UserKey;
use crate::user_identity::view::IdentityView;
use crate::{LapisEngine, Result};

/// Writes `settings` as a new signed version under `key`.
pub(super) fn write_settings(
    inner: &Inner,
    view: &IdentityView,
    key: &UserKey,
    settings: &IdentitySettings,
) -> Result<IdentitySettingsPayload, DocumentError> {
    let now = inner.documents.now_ms();
    let version = inner.store.next_version()?;
    let payload = IdentitySettingsPayload::new(version, now, settings);
    let bytes = payload.to_payload()?;
    check_payload_size(bytes.len())?;
    let envelope = key.sign_envelope(KIND_IDENTITY_SETTINGS, &bytes)?;
    let change = set_op(&envelope)?;
    let entity = view.user_id.as_str();
    inner
        .store
        .write_identity_op(OpKind::IdentitySettings, entity, change)?;
    inner.documents.note_settings(&payload.version);
    Ok(payload)
}

fn read(inner: &Inner) -> Result<IdentitySettings, DocumentError> {
    let view = require_ready(inner)?;
    Ok(load_settings(
        &inner.store,
        &view,
        inner.documents.now_ms(),
    )?)
}

fn set(inner: &Inner, input: IdentitySettingsInput) -> Result<IdentitySettings, DocumentError> {
    let view = require_ready(inner)?;
    let now = inner.documents.now_ms();
    let held = load_settings_doc(&inner.store, &view, now)?;
    let current = held.as_ref().map(|d| d.settings()).unwrap_or_default();
    let wanted = input.apply(&current);
    if wanted == current {
        return Ok(current);
    }
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(crate::user_identity::IdentityError::None)?;
    write_settings(inner, &view, key, &wanted)?;
    // The profile carries the relay settings; a user with no profile has nothing to republish.
    let has_profile = load_own(&inner.store, &view, now)?.is_some();
    if wanted.relay != current.relay && has_profile {
        publish_profile(inner, &view, |_| {})?;
    }
    if wanted.device_visibility != current.device_visibility {
        // Friends see the devices by the new visibility at once.
        inner.documents.mark_presence_dirty();
    }
    Ok(wanted)
}

impl LapisEngine {
    /// The identity settings in force: who may see which devices, and what a relay may hand
    /// over. The defaults (`type`, relay profile and stats) until `set_identity_settings`.
    /// Needs a ready identity. Since 0.1.0-beta.11.
    pub async fn identity_settings(&self) -> Result<IdentitySettings> {
        self.blocking(|inner| Ok(read(inner)?)).await
    }

    /// Changes the identity settings; a member left out keeps its value, and an input that
    /// changes nothing writes nothing. A change of the relay settings also publishes a new
    /// profile that carries them. Since 0.1.0-beta.11.
    pub async fn set_identity_settings(
        &self,
        input: IdentitySettingsInput,
    ) -> Result<IdentitySettings> {
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, move |inner| Ok(set(inner, input)?)).await
        })
        .await
    }
}
