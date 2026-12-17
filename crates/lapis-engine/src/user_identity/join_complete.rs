//! The joining device's side: the grant arrives, is opened with the one-time key and checked
//! against the user key it holds, and the identity is installed (`protocol/v1/lapis-identity.md`
//! §7.4).

use std::collections::HashSet;

use lapis_domain::{
    DeviceCertificate, DeviceList, DiagnosticLevel, DiagnosticSource, JoinGrantRecord,
    JoinRequestRecord, KIND_DEVICE_CERTIFICATE, KIND_DEVICE_LIST, OpChange, OpKind, SignedEnvelope,
    UserKeyRecord, base64url_decode, certificate_entity,
};
use lapis_store::IdentityOpRow;
use serde_json::Value;

use super::api::{current_state, is_ready, load, set_op};
use super::codes::IdentityError;
use super::dto::IdentityState;
use super::join_check::{is_expired, parse_request};
use super::join_mailbox::Mailbox;
use super::keys::{
    UserKey, delete_join_secret, delete_user_key, load_join_secret, store_user_key, verify_envelope,
};
use super::revoked_key;
use super::seal::open;
use crate::engine::Inner;
use crate::{EngineEvent, IdentityStateKind};

/// A grant that opened and checked out.
struct Granted {
    key: UserKey,
    grant: JoinGrantRecord,
    list: DeviceList,
}

/// The grants to try, lowest clock first: none when the newest op of the entity is a
/// tombstone (the request is over), else every value.
fn candidates(versions: &[IdentityOpRow]) -> Vec<&Value> {
    match versions.last() {
        Some(IdentityOpRow { value: Some(_), .. }) => {
            versions.iter().filter_map(|v| v.value.as_ref()).collect()
        }
        _ => Vec::new(),
    }
}

fn bad<E>(_: E) -> IdentityError {
    IdentityError::BadGrant
}

/// Opens one grant with the request's one-time secret and checks that its certificate names
/// this device, and that it and the device list verify against the key inside.
fn open_grant(
    inner: &Inner,
    record: &JoinRequestRecord,
    join_secret: &[u8; 32],
    value: &Value,
) -> Result<Granted, IdentityError> {
    let grant: JoinGrantRecord = serde_json::from_value(value.clone()).map_err(bad)?;
    if grant.request_id != record.request_id {
        return Err(IdentityError::BadGrant);
    }
    let sealed = base64url_decode(&grant.sealed).map_err(bad)?;
    let secret = open(&sealed, join_secret, &record.request_id)?;
    let key = UserKey::from_secret(&secret);
    let public = key.public();
    let certificate = verify_envelope(&grant.certificate, &public).map_err(bad)?;
    let certificate = DeviceCertificate::from_payload(&certificate).map_err(bad)?;
    let fits = grant.certificate.kind == KIND_DEVICE_CERTIFICATE
        && grant.device_list.kind == KIND_DEVICE_LIST
        && certificate.user_id == key.user_id()
        && certificate.device_id == inner.device_id;
    if !fits {
        return Err(IdentityError::BadGrant);
    }
    let list = verify_envelope(&grant.device_list, &public).map_err(bad)?;
    let list: DeviceList = serde_json::from_slice(&list).map_err(bad)?;
    let listed = list.certificates.iter().any(|c| c == &grant.certificate);
    if list.user_id != key.user_id() || !listed {
        return Err(IdentityError::BadGrant);
    }
    Ok(Granted { key, grant, list })
}

/// Whether the log holds a `userKey` version for the granted key that verifies. A garbled
/// op for the same entity, however new, does not count and never hides the real one.
fn holds_user_key(inner: &Inner, granted: &Granted) -> Result<bool, IdentityError> {
    let (public, user_id) = (granted.key.public(), granted.key.user_id());
    let versions = inner.store.identity_all_versions(OpKind::UserKey)?;
    Ok(versions.iter().any(|row| {
        let record = row.value.clone();
        let record = record.and_then(|v| serde_json::from_value::<UserKeyRecord>(v).ok());
        row.entity == user_id.as_str()
            && record.is_some_and(|r| {
                r.user_id == user_id && r.checked_public_key().is_ok_and(|k| k == public)
            })
    }))
}

/// The certificate entities with a version that verifies under the granted key and names that
/// entity; versions that do not are not held, whatever their clock.
fn held_certificates(inner: &Inner, granted: &Granted) -> Result<HashSet<String>, IdentityError> {
    let (public, user_id) = (granted.key.public(), granted.key.user_id());
    let versions = inner
        .store
        .identity_all_versions(OpKind::DeviceCertificate)?;
    let verified = versions.into_iter().filter_map(|row| {
        let envelope = serde_json::from_value::<SignedEnvelope>(row.value?).ok()?;
        let payload = verify_envelope(&envelope, &public).ok()?;
        let certificate = DeviceCertificate::from_payload(&payload).ok()?;
        let entity = certificate_entity(&user_id, &certificate.device_id);
        (entity == row.entity).then_some(entity)
    });
    Ok(verified.collect())
}

/// The ops that make the grant this device's identity, in one write: the `userKey` record
/// (unless the log has it already), this device's certificate, the live certificates of the
/// device list the log lacks, and the tombstones of the request and its grants.
fn grant_ops(
    inner: &Inner,
    granted: &Granted,
    request_id: &str,
) -> Result<Vec<(OpKind, String, OpChange)>, IdentityError> {
    let (key, user_id) = (&granted.key, granted.key.user_id());
    let mut ops = Vec::new();
    if !holds_user_key(inner, granted)? {
        let created = granted.list.created_at_ms;
        ops.push((
            OpKind::UserKey,
            user_id.to_string(),
            set_op(&key.record(created))?,
        ));
    }
    let own = certificate_entity(&user_id, &inner.device_id);
    ops.push((
        OpKind::DeviceCertificate,
        own.clone(),
        set_op(&granted.grant.certificate)?,
    ));
    // The others reach this device through sync as well; those it has are not overwritten, as
    // a newer certificate of theirs must not be shadowed by an older copy.
    let held = held_certificates(inner, granted)?;
    for envelope in &granted.list.certificates {
        let parsed = verify_envelope(envelope, &key.public())
            .ok()
            .and_then(|payload| DeviceCertificate::from_payload(&payload).ok());
        let Some(certificate) = parsed else { continue };
        let entity = certificate_entity(&user_id, &certificate.device_id);
        let skip = entity == own
            || granted.list.revoked.contains(&certificate.serial)
            || held.contains(&entity);
        if !skip {
            ops.push((OpKind::DeviceCertificate, entity, set_op(envelope)?));
        }
    }
    ops.push((
        OpKind::JoinRequest,
        request_id.to_owned(),
        OpChange::Tombstone,
    ));
    ops.push((
        OpKind::JoinGrant,
        request_id.to_owned(),
        OpChange::Tombstone,
    ));
    Ok(ops)
}

fn install(
    inner: &Inner,
    granted: &Granted,
    request_id: &str,
) -> Result<IdentityState, IdentityError> {
    let secrets = &*inner.identity.secrets;
    store_user_key(secrets, &granted.key)?;
    let written = grant_ops(inner, granted, request_id).and_then(|ops| {
        inner.store.write_identity_ops(ops)?;
        // Cleared last: a failed write leaves the marker as it was.
        inner.store.remove_setting(&revoked_key())?;
        Ok(())
    });
    if let Err(error) = written {
        let _ = delete_user_key(secrets);
        return Err(error);
    }
    // The identity is installed: a keychain that refuses this delete must not fail the join.
    if let Err(error) = delete_join_secret(secrets, request_id) {
        let message = format!("the one-time join key could not be deleted: {error}");
        let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Engine);
        inner.log.write(vec![crate::diagnostics::entry(
            level,
            source,
            error.code(),
            message,
            None,
        )]);
    }
    let now = inner.identity.now_ms();
    inner
        .identity
        .with_join(|memory| memory.end(request_id, now));
    let state = current_state(inner)?;
    if let Some(view) = load(inner)? {
        inner.identity.swap_seen(view.live_devices());
    }
    inner.publish(EngineEvent::IdentityChanged {
        state: IdentityStateKind::Ready,
    });
    inner.publish(EngineEvent::DevicesChanged);
    Ok(state)
}

/// Completes the join of this device's own request `request_id`. `None` state while no grant
/// has arrived. `identity.exists` when this device is ready; `identity.joinExpired` without an
/// own request (or after it expired), which also removes its one-time key;
/// `identity.badGrant` when grants are there and none of them is valid.
pub(super) fn complete(inner: &Inner, request_id: &str) -> Result<IdentityState, IdentityError> {
    if is_ready(inner)? {
        return Err(IdentityError::Exists);
    }
    let secrets = &*inner.identity.secrets;
    let mailbox = Mailbox::read(&inner.store)?;
    let own = mailbox
        .request_row(request_id)
        .and_then(parse_request)
        .filter(|record| record.device_id == inner.device_id);
    let Some(record) = own else {
        delete_join_secret(secrets, request_id)?;
        return Err(IdentityError::JoinExpired);
    };
    if is_expired(&record, inner.identity.now_ms()) {
        delete_join_secret(secrets, request_id)?;
        return Err(IdentityError::JoinExpired);
    }
    let join_secret = load_join_secret(secrets, request_id)?.ok_or(IdentityError::JoinExpired)?;
    let versions = inner
        .store
        .identity_op_versions(OpKind::JoinGrant, request_id)?;
    let grants = candidates(&versions);
    if grants.is_empty() {
        return Ok(IdentityState::None);
    }
    let opened = grants
        .into_iter()
        .find_map(|value| open_grant(inner, &record, &join_secret, value).ok());
    let granted = opened.ok_or(IdentityError::BadGrant)?;
    install(inner, &granted, request_id)
}

/// The own requests that are open and have a grant waiting: those worth a completion.
pub(super) fn waiting(inner: &Inner) -> Result<Vec<String>, IdentityError> {
    let now = inner.identity.now_ms();
    let mailbox = Mailbox::read(&inner.store)?;
    let own = mailbox
        .requests
        .iter()
        .filter_map(parse_request)
        .filter(|r| r.device_id == inner.device_id && !is_expired(r, now));
    Ok(own
        .filter(|r| {
            mailbox
                .grant_row(&r.request_id)
                .is_some_and(|g| g.value.is_some())
        })
        .map(|r| r.request_id)
        .collect())
}
