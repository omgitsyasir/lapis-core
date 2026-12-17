//! The presence document as this device builds it (`protocol/v1/lapis-identity.md` §10.1):
//! this device's own state from its live runs, merged with what the other own devices said, then
//! signed and sent to the friends. A private run counts as online with no game. Since
//! 0.1.0-beta.11.

use std::collections::HashSet;

use lapis_domain::{
    GameRef, KIND_PRESENCE, MAX_PRESENCE_TEXT_BYTES, OwnDeviceState, PresencePayload,
    PresenceState, UserId, check_payload_size, is_private, merge_presence,
};
use uuid::Uuid;

use super::Documents;
use super::codes::DocumentError;
use super::own_presence::send_own_presence;
use super::own_profile::load_settings;
use super::publisher::Sent;
use super::sink::{Audience, Outbound};
use super::stats_build::clip_bytes;
use crate::engine::Inner;
use crate::run_attributes::live_runs;
use crate::sync_devices::{device_dtos, own_os};
use crate::user_identity::IdentityError;
use crate::user_identity::api::require_ready;
use crate::user_identity::view::IdentityView;

impl Documents {
    /// When the run of `game_id` was first seen; `now_ms` if it was not before.
    fn run_start(&self, game_id: Uuid, now_ms: i64) -> i64 {
        let mut held = self
            .run_starts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *held.entry(game_id).or_insert(now_ms)
    }

    /// A run began: its start is the time of the event.
    pub(crate) fn note_run_started(&self, game_id: Uuid) {
        let now = self.now_ms();
        self.run_start(game_id, now);
    }

    /// Whether the presence last published by `user` says what `next` says: the version and
    /// the times are all that would differ.
    fn says_the_same(&self, user: &UserId, next: &PresencePayload) -> bool {
        let held = self
            .published
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        held.presence.as_ref().is_some_and(|(last, envelope)| {
            envelope.user_id == *user
                && last.state == next.state
                && last.game == next.game
                && last.devices == next.devices
        })
    }

    /// Forgets the starts of runs that are not live any more.
    fn keep_runs(&self, live: &HashSet<Uuid>) {
        let mut held = self
            .run_starts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        held.retain(|game, _| live.contains(game));
    }
}

/// What this device says of itself: `online`, or `inGame` with the newest run that is not
/// private; a private run (and a game the user hid) is `online` with no game.
pub(crate) fn own_state(inner: &Inner) -> Result<OwnDeviceState, DocumentError> {
    let now = inner.documents.now_ms();
    let runs = live_runs(inner);
    inner
        .documents
        .keep_runs(&runs.iter().map(|run| run.game_id).collect());
    let mut public: Option<(i64, GameRef)> = None;
    let mut hidden_run = false;
    for run in &runs {
        let Some(game) = inner.store.game(run.game_id)? else {
            continue;
        };
        let canonical = game.canonical_id.to_string();
        let shown = !is_private(&run.attributes)
            && !game.user.hidden
            && canonical.len() <= MAX_PRESENCE_TEXT_BYTES;
        if !shown {
            hidden_run = true;
            continue;
        }
        let started = inner.documents.run_start(run.game_id, now);
        let named = GameRef {
            canonical_id: canonical,
            name: clip_bytes(&game.title, MAX_PRESENCE_TEXT_BYTES),
        };
        if public.as_ref().is_none_or(|(at, _)| started >= *at) {
            public = Some((started, named));
        }
    }
    let (os, name) = this_device(inner)?;
    let (state, game, run_started_ms) = match public {
        Some((started, game)) => (PresenceState::InGame, Some(game), Some(started)),
        None => (PresenceState::Online, None, None),
    };
    Ok(OwnDeviceState {
        device_id: inner.device_id.clone(),
        os,
        name,
        state,
        game,
        run_started_ms,
        private: hidden_run && state == PresenceState::Online,
        issued_at_ms: now,
    })
}

/// The operating system and name of this device's record.
fn this_device(inner: &Inner) -> Result<(String, String), DocumentError> {
    let devices = device_dtos(&inner.store).map_err(|_| IdentityError::None)?;
    let own = devices.into_iter().find(|d| d.is_this_device);
    Ok(own.map_or_else(|| (own_os().to_owned(), String::new()), |d| (d.os, d.name)))
}

/// The other devices' told states, with the names of their device records.
fn other_states(inner: &Inner) -> Vec<OwnDeviceState> {
    let records = device_dtos(&inner.store).unwrap_or_default();
    let mut states = inner.documents.other_devices();
    for state in &mut states {
        if let Some(record) = records.iter().find(|d| d.device_id == state.device_id) {
            state.os.clone_from(&record.os);
            state.name.clone_from(&record.name);
        }
    }
    states
}

/// Builds, signs, keeps and sends the merged presence of this user. Unless `always`, nothing
/// is signed or sent when it says what the last one said: friends take only a few documents a
/// minute, and a run can change far more often than its presence does.
fn build_presence(
    inner: &Inner,
    view: &IdentityView,
    own: &OwnDeviceState,
    always: bool,
) -> Result<Sent, DocumentError> {
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    let now = inner.documents.now_ms();
    let visibility = load_settings(&inner.store, view, now)?.device_visibility;
    let merged = merge_presence(own, &other_states(inner), visibility, now);
    let payload = merged.into_payload(inner.store.next_version()?, now);
    if !always && inner.documents.says_the_same(&view.user_id, &payload) {
        return Ok(Sent::Unchanged);
    }
    payload.check()?;
    let bytes = payload.to_payload()?;
    check_payload_size(bytes.len())?;
    let envelope = key.sign_envelope(KIND_PRESENCE, &bytes)?;
    let out = Outbound::from_envelope(Audience::Friends, &envelope, None)?;
    inner.documents.set_presence(payload, envelope);
    inner.documents.send(out);
    Ok(Sent::Out)
}

/// Publishes the presence and tells the other own devices how this one is. The friends are
/// sent it when it changed, or `always`. Nothing happens on a device that is not ready; no
/// offline document exists.
pub(crate) fn publish_presence(inner: &Inner, always: bool) -> Result<Sent, DocumentError> {
    let view = match require_ready(inner) {
        Ok(view) => view,
        Err(IdentityError::None | IdentityError::Revoked) => return Ok(Sent::NotReady),
        Err(other) => return Err(other.into()),
    };
    let own = own_state(inner)?;
    send_own_presence(inner, &view, &own);
    build_presence(inner, &view, &own, always)
}

#[cfg(test)]
#[path = "presence_build_tests.rs"]
mod tests;
