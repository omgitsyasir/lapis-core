//! `ownPresence`: what one own device tells the others about itself, and the table that keeps
//! the newest message of each (`protocol/v1/lapis-identity.md` §10.2). It is signed by the user
//! key, sent to the own devices only, never stored in the op log. Since 0.1.0-beta.11.

use std::collections::BTreeMap;

use lapis_domain::{
    GameRef, Hlc, KIND_OWN_PRESENCE, MAX_PRESENCE_TEXT_BYTES, OWN_PRESENCE_TTL_MS, OwnDeviceState,
    PresenceState, SignedEnvelope,
};
use serde::{Deserialize, Serialize};

use super::Documents;
use super::codes::DocumentError;
use super::sink::{Audience, Outbound};
use crate::engine::Inner;
use crate::user_identity::IdentityError;
use crate::user_identity::keys::verify_envelope;
use crate::user_identity::view::IdentityView;

/// The payload of an `ownPresence` envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OwnPresencePayload {
    pub version: String,
    pub issued_at_ms: i64,
    pub device_id: String,
    pub state: PresenceState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<GameRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_started_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private: Option<bool>,
}

impl OwnPresencePayload {
    fn of(state: &OwnDeviceState, version: Hlc) -> Self {
        Self {
            version: version.to_string(),
            issued_at_ms: state.issued_at_ms,
            device_id: state.device_id.clone(),
            state: state.state,
            game: state.game.clone(),
            run_started_at_ms: state.run_started_ms,
            private: state.private.then_some(true),
        }
    }

    fn well_formed(&self) -> bool {
        let game_ok = self.game.as_ref().is_none_or(|g| {
            !g.canonical_id.is_empty()
                && g.canonical_id.len() <= MAX_PRESENCE_TEXT_BYTES
                && g.name.len() <= MAX_PRESENCE_TEXT_BYTES
        });
        let id_ok = !self.device_id.is_empty() && self.device_id.len() <= MAX_PRESENCE_TEXT_BYTES;
        game_ok && id_ok && self.version.parse::<Hlc>().is_ok()
    }

    /// The state of the device, with the names to be filled from its record.
    fn device_state(&self) -> OwnDeviceState {
        OwnDeviceState {
            device_id: self.device_id.clone(),
            os: String::new(),
            name: String::new(),
            state: self.state,
            game: self.game.clone(),
            run_started_ms: self.run_started_at_ms,
            private: self.private.unwrap_or(false),
            issued_at_ms: self.issued_at_ms,
        }
    }
}

/// The newest message of each other device, in memory only.
#[derive(Debug, Default)]
pub(crate) struct OwnDevices {
    by_device: BTreeMap<String, (String, OwnDeviceState)>,
}

impl OwnDevices {
    /// Keeps `state` when its `version` is newer than the held one; true when what the device
    /// says (state, game, privacy) changed. Entries past their time are dropped on the way.
    fn put(&mut self, version: &str, state: OwnDeviceState, now_ms: i64) -> bool {
        self.by_device
            .retain(|_, (_, s)| now_ms.saturating_sub(s.issued_at_ms) <= OWN_PRESENCE_TTL_MS);
        let held = self.by_device.get(&state.device_id);
        if held.is_some_and(|(v, _)| v.as_str() >= version) {
            return false;
        }
        let same = held.is_some_and(|(_, s)| {
            (s.state, &s.game, s.private) == (state.state, &state.game, state.private)
        });
        self.by_device
            .insert(state.device_id.clone(), (version.to_owned(), state));
        !same
    }

    fn states(&self) -> Vec<OwnDeviceState> {
        self.by_device.values().map(|(_, s)| s.clone()).collect()
    }
}

impl Documents {
    /// The other devices' states that were told, for merging.
    pub(crate) fn other_devices(&self) -> Vec<OwnDeviceState> {
        let held = self
            .own_devices
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        held.states()
    }
}

/// The signed message with this device's own `state`.
pub(crate) fn build_own_presence(
    inner: &Inner,
    view: &IdentityView,
    state: &OwnDeviceState,
) -> Result<SignedEnvelope, DocumentError> {
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    let payload = OwnPresencePayload::of(state, inner.store.next_version()?);
    let bytes = serde_json::to_vec(&payload).map_err(lapis_store::StoreError::from)?;
    Ok(key.sign_envelope(KIND_OWN_PRESENCE, &bytes)?)
}

/// Tells the other own devices how this one is. Nothing is sent from a device that is not
/// ready; a failure is left for the next change.
pub(crate) fn send_own_presence(inner: &Inner, view: &IdentityView, state: &OwnDeviceState) {
    let sent = build_own_presence(inner, view, state)
        .and_then(|envelope| Outbound::from_envelope(Audience::OwnDevices, &envelope, None));
    if let Ok(out) = sent {
        inner.documents.send(out);
    }
}

/// Takes in an `ownPresence` from `from_device`, the device the transport proved it came
/// from. It counts only when the signature verifies under this user's key, the device named
/// in it is the sender, a device other than this one with a live certificate, the time is not
/// ahead nor past the 20 minutes, and its version is newer than the one held. True when the
/// device's state changed (the merged presence may be different now); anything refused is
/// ignored without a word.
pub(crate) fn accept_own_presence(
    inner: &Inner,
    view: &IdentityView,
    from_device: &str,
    envelope: &SignedEnvelope,
) -> Result<bool, DocumentError> {
    let now = inner.documents.now_ms();
    let parsed = (envelope.kind == KIND_OWN_PRESENCE && envelope.user_id == view.user_id)
        .then(|| verify_envelope(envelope, &view.public_key).ok())
        .flatten()
        .and_then(|bytes| serde_json::from_slice::<OwnPresencePayload>(&bytes).ok());
    let Some(payload) = parsed.filter(OwnPresencePayload::well_formed) else {
        return Ok(false);
    };
    let sender_is_named = payload.device_id == from_device && from_device != inner.device_id;
    let certified = view.live_certificate(&payload.device_id).is_some();
    let in_time = payload.meta_ok(now);
    if !(sender_is_named && certified && in_time) {
        return Ok(false);
    }
    let mut held = inner
        .documents
        .own_devices
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let changed = held.put(&payload.version, payload.device_state(), now);
    drop(held);
    if changed {
        // The merged presence may be another one now.
        inner.documents.mark_presence_dirty();
    }
    Ok(changed)
}

impl OwnPresencePayload {
    /// Not more than 10 minutes ahead, not past the 20 minutes it counts.
    fn meta_ok(&self, now_ms: i64) -> bool {
        let meta = lapis_domain::DocMeta {
            version: self.version.clone(),
            issued_at_ms: self.issued_at_ms,
        };
        meta.check(now_ms).is_ok()
            && now_ms.saturating_sub(self.issued_at_ms) <= OWN_PRESENCE_TTL_MS
    }
}

#[cfg(test)]
#[path = "own_presence_tests.rs"]
mod tests;
