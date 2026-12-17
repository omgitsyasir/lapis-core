//! The own profile and identity settings: read as the newest op that verifies, and published
//! as a new signed version (`protocol/v1/lapis-identity.md` §9.1, §10). Since 0.1.0-beta.11.

use lapis_domain::{
    FUTURE_SKEW_MS, IdentitySettings, IdentitySettingsPayload, KIND_IDENTITY_SETTINGS,
    KIND_PROFILE, OpKind, ProfilePayload, SignedEnvelope, check_payload_size,
};
use lapis_store::{Store, StoreError};

use super::codes::DocumentError;
use super::signed_read::newest_verifying;
use crate::engine::Inner;
use crate::user_identity::api::set_op;
use crate::user_identity::keys::verify_envelope;
use crate::user_identity::view::IdentityView;

/// The newest `profile` op of this user that verifies, whose time is acceptable (not more than
/// 10 minutes ahead of `now_ms`, so a future-dated one cannot win forever), and its payload.
pub(crate) fn load_own(
    store: &Store,
    view: &IdentityView,
    now_ms: i64,
) -> Result<Option<(ProfilePayload, SignedEnvelope)>, StoreError> {
    let found = newest_verifying(store, OpKind::Profile, view.user_id.as_str(), |envelope| {
        if envelope.kind != KIND_PROFILE {
            return None;
        }
        let bytes = verify_envelope(envelope, &view.public_key).ok()?;
        let payload = ProfilePayload::from_payload(&bytes).ok()?;
        payload.meta().check(now_ms).ok()?;
        Some((payload, envelope.clone()))
    })?;
    Ok(found.map(|(own, _)| own))
}

/// The newest `identitySettings` op of this user that verifies, the same way.
pub(crate) fn load_settings_doc(
    store: &Store,
    view: &IdentityView,
    now_ms: i64,
) -> Result<Option<IdentitySettingsPayload>, StoreError> {
    let found = newest_verifying(
        store,
        OpKind::IdentitySettings,
        view.user_id.as_str(),
        |envelope| {
            if envelope.kind != KIND_IDENTITY_SETTINGS {
                return None;
            }
            let bytes = verify_envelope(envelope, &view.public_key).ok()?;
            let payload = IdentitySettingsPayload::from_payload(&bytes).ok()?;
            payload.meta().check(now_ms).ok()?;
            Some(payload)
        },
    )?;
    Ok(found.map(|(payload, _)| payload))
}

/// The settings in force: the newest verifying document's, else the defaults.
pub(crate) fn load_settings(
    store: &Store,
    view: &IdentityView,
    now_ms: i64,
) -> Result<IdentitySettings, StoreError> {
    let document = load_settings_doc(store, view, now_ms)?;
    Ok(document.map(|d| d.settings()).unwrap_or_default())
}

/// Writes a new signed version of the profile: the newest one that verifies (or a fresh one)
/// with `edit` applied, the relay settings of the identity settings, a version from the
/// store's clock and the time now. Nothing is written when the result does not check.
pub(crate) fn publish_profile(
    inner: &Inner,
    view: &IdentityView,
    edit: impl FnOnce(&mut ProfilePayload),
) -> Result<ProfilePayload, DocumentError> {
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(crate::user_identity::IdentityError::None)?;
    let now = inner.documents.now_ms();
    let version = inner.store.next_version()?;
    let mut payload = match load_own(&inner.store, view, now)? {
        Some((own, _)) => own,
        None => ProfilePayload::new(version, now, ""),
    };
    payload.version = version.to_string();
    payload.issued_at_ms = now;
    edit(&mut payload);
    payload.normalize();
    payload.relay = load_settings(&inner.store, view, now)?.relay;
    payload.check()?;
    let bytes = payload.to_payload()?;
    check_payload_size(bytes.len())?;
    let envelope = key.sign_envelope(KIND_PROFILE, &bytes)?;
    let change = set_op(&envelope)?;
    inner
        .store
        .write_identity_op(OpKind::Profile, view.user_id.as_str(), change)?;
    inner.documents.note_profile(&payload.version);
    super::outbound::send_profile(inner, view);
    Ok(payload)
}

/// Whether publishing the profile again would settle its relay settings for good, so that two
/// devices never take turns and one device never writes at every merge. It does when the
/// newest settings the user key signed are readable here (else another device may know newer
/// ones), and a new op would be both newer than the profile it replaces (a clock far ahead
/// would stay on top) and within the 10 minutes this device itself accepts; and never over a
/// newer profile the user key signed that this build cannot read (a newer client's).
fn repair_holds(inner: &Inner, view: &IdentityView, now_ms: i64) -> Result<bool, StoreError> {
    let entity = view.user_id.as_str();
    let store = &inner.store;
    let signed = newest_verifying(store, OpKind::IdentitySettings, entity, |envelope| {
        let bytes = verify_envelope(envelope, &view.public_key).ok()?;
        (envelope.kind == KIND_IDENTITY_SETTINGS).then_some(bytes)
    })?;
    let readable = signed.is_some_and(|(bytes, _)| {
        IdentitySettingsPayload::from_payload(&bytes)
            .is_ok_and(|payload| payload.meta().check(now_ms).is_ok())
    });
    let held = newest_verifying(store, OpKind::Profile, entity, |envelope| {
        let bytes = verify_envelope(envelope, &view.public_key).ok()?;
        let payload = ProfilePayload::from_payload(&bytes);
        match payload {
            // Signed and newer than anything readable: it is not to be written over.
            Err(_) => Some(false),
            Ok(payload) => payload.meta().check(now_ms).ok().map(|_| true),
        }
    })?;
    let Some((true, row)) = held else {
        return Ok(false);
    };
    let next = store.next_version()?;
    let limit = now_ms.saturating_add(FUTURE_SKEW_MS);
    let accepted = i64::try_from(next.wall).is_ok_and(|wall| wall <= limit);
    Ok(readable && accepted && next > row.hlc)
}

/// Whether a merge brought an own profile or identity settings newer than the host was last
/// told about (a device that joins gets them with its first pull). A profile that says
/// something else about the relay than the newest settings (it was published by a device that
/// had not seen the change) is published again with the settings' value; every device does
/// the same, so they converge on one.
pub(crate) fn own_landed(inner: &Inner, view: &IdentityView) -> Result<bool, StoreError> {
    let now = inner.documents.now_ms();
    let held = load_own(&inner.store, view, now)?;
    let settings = load_settings_doc(&inner.store, view, now)?;
    let profile_version = held.as_ref().map(|(payload, _)| payload.version.clone());
    let settings_version = settings.as_ref().map(|payload| payload.version.clone());
    let news = inner
        .documents
        .landed(profile_version.as_deref(), settings_version.as_deref());
    let stale_relay = held
        .zip(settings)
        .is_some_and(|((profile, _), settings)| profile.relay != settings.relay);
    if stale_relay && repair_holds(inner, view, now)? {
        // A failure is left for the next merge.
        let _ = publish_profile(inner, view, |_| {});
    }
    Ok(news)
}
