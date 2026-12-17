//! Reading and cleaning the join mailbox (`protocol/v1/lapis-identity.md` §7).

use lapis_domain::{OpChange, OpKind};
use lapis_store::{IdentityOpRow, Store};

use super::codes::IdentityError;
use super::join_check::{is_expired, parse_request};
use super::keys::delete_join_secret;
use crate::engine::Inner;

/// The newest op of each request and each grant, as the log holds them.
pub(super) struct Mailbox {
    pub requests: Vec<IdentityOpRow>,
    pub grants: Vec<IdentityOpRow>,
}

impl Mailbox {
    pub(super) fn read(store: &Store) -> Result<Self, IdentityError> {
        Ok(Self {
            requests: store.identity_ops(OpKind::JoinRequest)?,
            grants: store.identity_ops(OpKind::JoinGrant)?,
        })
    }

    /// The newest op of a request, a tombstone included.
    pub(super) fn request_row(&self, request_id: &str) -> Option<&IdentityOpRow> {
        self.requests.iter().find(|r| r.entity == request_id)
    }

    /// The newest op of a grant, a tombstone included.
    pub(super) fn grant_row(&self, request_id: &str) -> Option<&IdentityOpRow> {
        self.grants.iter().find(|r| r.entity == request_id)
    }
}

/// Deletes the record of `kind` for `request_id`.
pub(super) fn tombstone(
    store: &Store,
    kind: OpKind,
    request_id: &str,
) -> Result<(), IdentityError> {
    store.write_identity_op(kind, request_id, OpChange::Tombstone)?;
    Ok(())
}

/// Tombstones the expired records this device wrote: its own requests (with their one-time
/// keys) and the grants it wrote. Each device cleans only its own, so no two devices race.
pub(super) fn sweep_own(inner: &Inner) -> Result<(), IdentityError> {
    let now = inner.identity.now_ms();
    let mailbox = Mailbox::read(&inner.store)?;
    let own = &inner.device_id;
    let mut ops = Vec::new();
    let mut expired = Vec::new();
    for row in &mailbox.requests {
        let Some(record) = parse_request(row) else {
            continue;
        };
        if record.device_id == *own && is_expired(&record, now) {
            ops.push((
                OpKind::JoinRequest,
                record.request_id.clone(),
                OpChange::Tombstone,
            ));
            expired.push(record.request_id);
        }
    }
    for row in &mailbox.grants {
        if row.device_id != *own || row.value.is_none() {
            continue;
        }
        // Over when its request ran out, or is gone.
        let over =
            mailbox
                .request_row(&row.entity)
                .is_some_and(|request| match parse_request(request) {
                    Some(record) => is_expired(&record, now),
                    None => request.value.is_none(),
                });
        if over {
            ops.push((OpKind::JoinGrant, row.entity.clone(), OpChange::Tombstone));
        }
    }
    if ops.is_empty() {
        return Ok(());
    }
    inner.store.write_identity_ops(ops)?;
    for id in expired {
        delete_join_secret(&*inner.identity.secrets, &id)?;
        inner.identity.with_join(|memory| memory.end(&id, now));
    }
    Ok(())
}
