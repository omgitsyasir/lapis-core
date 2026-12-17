//! What follows a merge that brought identity or join mailbox ops: finding out that this device
//! was revoked, telling the host about devices that joined, were revoked or asked to join, and
//! finishing this device's own join when its grant has arrived.

use std::collections::BTreeSet;
use std::sync::Arc;

use lapis_domain::DiagnosticLevel;
use lapis_domain::DiagnosticSource;
use lapis_store::MergeReport;

use super::codes::IdentityError;
use super::dto::IdentityStateKind;
use super::join_check::{approvable, open_requests};
use super::join_complete::{complete, waiting};
use super::join_mailbox::{Mailbox, sweep_own};
use super::keys::delete_user_key;
use super::view::IdentityView;
use super::{is_revoked, note_conflicts, note_skipped, revoked_key};
use crate::EngineEvent;
use crate::engine::Inner;
use crate::sync_effects::blocking;

/// Acts on a merge's report. Whatever fails is left for the next merge.
pub(crate) async fn after_merge(inner: &Arc<Inner>, report: &MergeReport) {
    if !report.identity_changed && !report.join_mailbox_changed {
        return;
    }
    let (identity, mailbox) = (report.identity_changed, report.join_mailbox_changed);
    let _one = inner.identity.lock.lock().await;
    let events = blocking(inner, move |inner| {
        let mut events = if identity {
            reconcile(inner)?
        } else {
            Vec::new()
        };
        if mailbox {
            events.extend(join_mailbox(inner)?);
        }
        Ok(events)
    })
    .await;
    for event in events.unwrap_or_default() {
        inner.publish(event);
    }
}

/// What the mailbox's new records ask of this device: clean up its own expired ones, tell the
/// host of each new request when this device can grant it, and complete its own join when a
/// grant is there. A grant that does not open is logged and leaves the request as it is.
fn join_mailbox(inner: &Inner) -> Result<Vec<EngineEvent>, IdentityError> {
    sweep_own(inner)?;
    if is_revoked(&inner.store)? {
        // A revoked device can join again, but can't grant.
        return finish_own_join(inner);
    }
    let Some(view) = IdentityView::load(&inner.store, &*inner.identity.secrets)? else {
        return finish_own_join(inner);
    };
    if view.ready_key(&inner.device_id).is_none() {
        return finish_own_join(inner);
    }
    let mailbox = Mailbox::read(&inner.store)?;
    let open = open_requests(&mailbox.requests, &mailbox.grants, inner.identity.now_ms());
    Ok(approvable(&open, &inner.device_id)
        .into_iter()
        .filter(|r| inner.identity.announce_once(&r.request_id))
        .map(|r| EngineEvent::JoinRequested {
            request_id: r.request_id,
            device_id: r.device_id,
            name: r.name,
            os: r.os,
        })
        .collect())
}

/// Completes each own request whose grant has arrived. Its events are sent by `complete`.
fn finish_own_join(inner: &Inner) -> Result<Vec<EngineEvent>, IdentityError> {
    for request_id in waiting(inner)? {
        match complete(inner, &request_id) {
            Ok(_) => break,
            Err(error) => {
                let message = format!("a join grant could not be used: {error}");
                let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Engine);
                let entry = crate::diagnostics::entry(level, source, error.code(), message, None);
                inner.log.write(vec![entry]);
            }
        }
    }
    Ok(Vec::new())
}

fn reconcile(inner: &Inner) -> Result<Vec<EngineEvent>, IdentityError> {
    if is_revoked(&inner.store)? {
        return Ok(Vec::new());
    }
    // A rotation that was written but not promoted, before the view names the key.
    crate::user_documents::finish_rotation(inner)?;
    let Some(view) = IdentityView::load(&inner.store, &*inner.identity.secrets)? else {
        return Ok(Vec::new());
    };
    note_skipped(inner, view.skipped);
    note_conflicts(inner, &view.conflicts);
    let own = &inner.device_id;
    // A revoked certificate, or a key that a verified rotation replaced: either way this
    // device can no longer act as the user, and must not look as if it could.
    if view.is_revoked(own) || view.holds_replaced_key() {
        delete_user_key(&*inner.identity.secrets)?;
        inner.store.set_setting(&revoked_key(), &true)?;
        inner.identity.swap_seen(BTreeSet::new());
        let mut events = vec![EngineEvent::IdentityChanged {
            state: IdentityStateKind::None,
        }];
        if view.is_revoked(own) {
            events.push(EngineEvent::DeviceRevoked {
                device_id: own.clone(),
            });
        }
        events.push(EngineEvent::DevicesChanged);
        return Ok(events);
    }
    if view.ready_key(own).is_none() {
        return Ok(Vec::new());
    }
    let landed = crate::user_documents::own_landed(inner, &view)?;
    let ready = EngineEvent::IdentityChanged {
        state: IdentityStateKind::Ready,
    };
    if inner.identity.swap_seen(view.live_devices()) {
        return Ok(vec![EngineEvent::DevicesChanged, ready]);
    }
    Ok(if landed { vec![ready] } else { Vec::new() })
}
