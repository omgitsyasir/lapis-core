//! The join calls of [`LapisEngine`] (`docs/reference/engine/identity.md`): a device with no
//! identity asks for one through the join mailbox, and a ready device grants it
//! (`protocol/v1/lapis-identity.md` §7).

use lapis_domain::{
    JOIN_TTL_MS, JoinGrantRecord, JoinRequestRecord, MAX_JOIN_NAME_BYTES, MAX_JOIN_OS_BYTES,
    MAX_LIVE_DEVICES, OpKind, base64url_encode, certificate_entity, clean_label, codes_match,
    join_code,
};

use super::api::{is_ready, load, require_ready, set_op};
use super::codes::IdentityError;
use super::dto::{IdentityState, JoinRequestDto, JoinRequestInfo};
use super::join_check::{
    approvable, is_expired, is_full, open_requests, parse_request, real_code, shares_code,
};
use super::join_mailbox::{Mailbox, sweep_own, tombstone};
use super::keys::{delete_join_secret, new_serial, store_join_secret};
use super::random::random_bytes;
use super::seal::{new_join_pair, seal};
use crate::engine::Inner;
use crate::sync_devices::device_dtos;
use crate::sync_effects::blocking;
use crate::{EngineEvent, IdentityStateKind, LapisEngine, Result};

/// A random (version 4) UUID in lower-case text, from the operating system's randomness.
fn new_request_id() -> Result<String, IdentityError> {
    let id = uuid::Builder::from_random_bytes(random_bytes::<16>()?).into_uuid();
    Ok(id.hyphenated().to_string())
}

/// This device's name and operating system as the request says them.
fn own_label(inner: &Inner) -> Result<(String, String), IdentityError> {
    let devices = device_dtos(&inner.store)?;
    let own = devices.into_iter().find(|d| d.is_this_device);
    let (name, os) = own.map(|d| (d.name, d.os)).unwrap_or_default();
    let name = clean_label(&name, MAX_JOIN_NAME_BYTES).unwrap_or_else(|_| "Device".to_owned());
    let os = clean_label(&os, MAX_JOIN_OS_BYTES).unwrap_or_else(|_| "unknown".to_owned());
    Ok((name, os))
}

fn begin(inner: &Inner) -> Result<JoinRequestDto, IdentityError> {
    if is_ready(inner)? {
        return Err(IdentityError::Exists);
    }
    sweep_own(inner)?;
    let now = inner.identity.now_ms();
    let mailbox = Mailbox::read(&inner.store)?;
    if is_full(
        &open_requests(&mailbox.requests, &mailbox.grants, now),
        &inner.device_id,
    ) {
        return Err(IdentityError::TooMany);
    }
    let (secret, join_key) = new_join_pair()?;
    let request_id = new_request_id()?;
    let (name, os) = own_label(inner)?;
    let record = JoinRequestRecord {
        request_id: request_id.clone(),
        device_id: inner.device_id.clone(),
        join_key: base64url_encode(&join_key),
        name,
        os,
        created_at_ms: now,
        expires_at_ms: now + JOIN_TTL_MS,
    };
    record.check()?;
    // The key is kept before the request is written: a request nobody can answer is worse
    // than a key nobody asked for.
    let secrets = &*inner.identity.secrets;
    store_join_secret(secrets, &request_id, &secret)?;
    let written = set_op(&record).and_then(|op| {
        Ok(inner
            .store
            .write_identity_op(OpKind::JoinRequest, &request_id, op)?)
    });
    if let Err(error) = written {
        let _ = delete_join_secret(secrets, &request_id);
        return Err(error);
    }
    Ok(JoinRequestDto {
        code: join_code(&request_id, &join_key),
        request_id,
        device_id: record.device_id,
        join_key: record.join_key,
        name: record.name,
        os: record.os,
        created_at_ms: record.created_at_ms,
        expires_at_ms: record.expires_at_ms,
    })
}

fn list(inner: &Inner) -> Result<Vec<JoinRequestInfo>, IdentityError> {
    require_ready(inner)?;
    sweep_own(inner)?;
    let mailbox = Mailbox::read(&inner.store)?;
    let open = open_requests(&mailbox.requests, &mailbox.grants, inner.identity.now_ms());
    Ok(approvable(&open, &inner.device_id)
        .into_iter()
        .map(|r| JoinRequestInfo {
            request_id: r.request_id,
            device_id: r.device_id,
            name: r.name,
            os: r.os,
            created_at_ms: r.created_at_ms,
            expires_at_ms: r.expires_at_ms,
        })
        .collect())
}

/// Approves `request_id` for the code `typed`. `code_of` says what a request's code is; the
/// engine always passes [`real_code`], tests pass another to force two requests to one code.
pub(super) fn approve_with(
    inner: &Inner,
    request_id: &str,
    typed: &str,
    code_of: &dyn Fn(&JoinRequestRecord) -> String,
) -> Result<(), IdentityError> {
    let view = require_ready(inner)?;
    sweep_own(inner)?;
    let now = inner.identity.now_ms();
    let identity = &inner.identity;
    if identity.with_join(|memory| memory.is_ended(request_id, now)) {
        return Err(IdentityError::Stale);
    }
    let ended = |error: IdentityError| {
        identity.with_join(|memory| memory.end(request_id, now));
        error
    };
    let mailbox = Mailbox::read(&inner.store)?;
    let row = mailbox
        .request_row(request_id)
        .ok_or(IdentityError::JoinExpired)?;
    if row.value.is_none() || mailbox.grant_row(request_id).is_some() {
        return Err(ended(IdentityError::Stale));
    }
    let record = parse_request(row).ok_or(IdentityError::JoinExpired)?;
    if is_expired(&record, now) {
        return Err(ended(IdentityError::JoinExpired));
    }
    let open = open_requests(&mailbox.requests, &mailbox.grants, now);
    let candidates = approvable(&open, &inner.device_id);
    if !candidates.iter().any(|r| r.request_id == request_id) {
        // One of the oldest extra requests of a device, or this device's own.
        return Err(IdentityError::JoinExpired);
    }
    if shares_code(&candidates, request_id, code_of) {
        return Err(IdentityError::CodeMismatch);
    }
    if !codes_match(typed, &code_of(&record)) {
        if identity.with_join(|memory| memory.mismatch(request_id, now)) {
            tombstone(&inner.store, OpKind::JoinRequest, request_id)?;
            return Err(ended(IdentityError::Cancelled));
        }
        return Err(IdentityError::CodeMismatch);
    }
    if view.live().count() >= MAX_LIVE_DEVICES {
        return Err(IdentityError::TooMany);
    }
    let key = view
        .ready_key(&inner.device_id)
        .ok_or(IdentityError::None)?;
    let sealed = seal(&key.secret(), &record.join_key_bytes()?, request_id)?;
    let certificate = key.certify(&record.device_id, Vec::new(), &new_serial()?, now)?;
    let version = inner
        .store
        .newest_identity_hlc()?
        .ok_or(IdentityError::None)?;
    let joining = Some((record.device_id.as_str(), &certificate));
    let device_list = view.signed_device_list(key, version, now, joining)?;
    let grant = JoinGrantRecord {
        request_id: request_id.to_owned(),
        sealed: base64url_encode(&sealed),
        certificate: certificate.clone(),
        device_list,
    };
    inner.store.write_identity_ops(vec![
        (
            OpKind::DeviceCertificate,
            certificate_entity(&view.user_id, &record.device_id),
            set_op(&certificate)?,
        ),
        (OpKind::JoinGrant, request_id.to_owned(), set_op(&grant)?),
    ])?;
    identity.with_join(|memory| memory.end(request_id, now));
    if let Some(view) = load(inner)? {
        identity.swap_seen(view.live_devices());
    }
    inner.publish(EngineEvent::DevicesChanged);
    inner.publish(EngineEvent::IdentityChanged {
        state: IdentityStateKind::Ready,
    });
    Ok(())
}

fn reject(inner: &Inner, request_id: &str) -> Result<(), IdentityError> {
    require_ready(inner)?;
    let now = inner.identity.now_ms();
    let mailbox = Mailbox::read(&inner.store)?;
    let row = mailbox
        .request_row(request_id)
        .ok_or(IdentityError::JoinExpired)?;
    let answered = row.value.is_none() || mailbox.grant_row(request_id).is_some();
    if answered || inner.identity.with_join(|m| m.is_ended(request_id, now)) {
        return Err(IdentityError::Stale);
    }
    tombstone(&inner.store, OpKind::JoinRequest, request_id)?;
    inner
        .identity
        .with_join(|memory| memory.end(request_id, now));
    Ok(())
}

impl LapisEngine {
    /// Asks the user's other devices for the identity: writes a join request, keeps its
    /// one-time key in the keychain and returns the code to show. The code is returned only
    /// here. `identity.exists` when this device is ready; `join.tooMany` with 3 open requests of
    /// this device or 10 in all.
    pub async fn begin_join(&self) -> Result<JoinRequestDto> {
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, |inner| Ok(begin(inner)?)).await
        })
        .await
    }

    /// The open join requests of other devices, oldest first. They carry no code.
    pub async fn join_requests(&self) -> Result<Vec<JoinRequestInfo>> {
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, |inner| Ok(list(inner)?)).await
        })
        .await
    }

    /// Grants the identity to the device that made `request_id`, when `code` (as shown on that
    /// device, in any case, with or without spaces and dashes) is right. The first wrong code
    /// is `join.codeMismatch`; the second cancels the request (`join.cancelled`).
    pub async fn approve_join(&self, request_id: &str, code: &str) -> Result<()> {
        let (id, code) = (request_id.to_owned(), code.to_owned());
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            let work = move |inner: &Inner| Ok(approve_with(inner, &id, &code, &real_code)?);
            blocking(&inner, work).await
        })
        .await
    }

    /// Deletes a join request without granting it.
    pub async fn reject_join(&self, request_id: &str) -> Result<()> {
        let id = request_id.to_owned();
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, move |inner| Ok(reject(inner, &id)?)).await
        })
        .await
    }

    /// Finishes a join once the grant has synced in; a device does this by itself, so a host
    /// calls it after a restart. `{state: none}` while the grant has not arrived.
    pub async fn complete_join(&self, request_id: &str) -> Result<IdentityState> {
        let id = request_id.to_owned();
        self.run(|inner| async move {
            let _one = inner.identity.lock.lock().await;
            blocking(&inner, move |inner| {
                Ok(super::join_complete::complete(inner, &id)?)
            })
            .await
        })
        .await
    }
}
