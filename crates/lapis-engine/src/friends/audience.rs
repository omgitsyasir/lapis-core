//! Who a message goes to (`protocol/v1/lapis-identity.md` §16.7): each item of the outbox
//! becomes one job for each user it is for, with the transports known now.

use lapis_domain::{FriendState, TransportId, UserId};

use super::codes::FriendError;
use super::dispatch::Job;
use super::records::{load, load_all, transports};
use super::transport::FriendSend;
use crate::engine::Inner;
use crate::user_documents::sink::{Audience, Outbound};

fn job(user_id: UserId, transports: Vec<TransportId>, out: &Outbound) -> Job {
    Job {
        send: FriendSend {
            user_id,
            transports,
            message: out.message.clone(),
            ttl_seconds: out.ttl_seconds,
        },
    }
}

fn one_user(inner: &Inner, user: &UserId, out: &Outbound) -> Result<Vec<Job>, FriendError> {
    let record = load(&inner.store, user)?;
    let mut ids = match &record {
        Some(record) if record.state == FriendState::Blocked => return Ok(Vec::new()),
        Some(record) => transports(&inner.store, record)?,
        None => Vec::new(),
    };
    if ids.is_empty() {
        ids.clone_from(&out.reach);
    }
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![job(user.clone(), ids, out)])
}

/// The jobs of `out`; none when nobody can be written to.
pub(super) fn resolve(inner: &Inner, out: &Outbound) -> Result<Vec<Job>, FriendError> {
    match &out.audience {
        Audience::User(user) => one_user(inner, user, out),
        Audience::Friends => {
            let mut jobs = Vec::new();
            for record in load_all(&inner.store)? {
                if record.state != FriendState::Friend {
                    continue;
                }
                let ids = transports(&inner.store, &record)?;
                if !ids.is_empty() {
                    jobs.push(job(record.user_id, ids, out));
                }
            }
            Ok(jobs)
        }
    }
}
