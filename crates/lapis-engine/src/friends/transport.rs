//! Which sidecar carries friend messages, the seam to it for what must be waited for, and the
//! `friend.forgetPeer` calls of a removal or a block: made once, neither stored nor retried.

use std::collections::BTreeSet;
use std::fmt::{Debug, Formatter};
use std::sync::{Arc, PoisonError};

use lapis_domain::{DiagnosticLevel, DiagnosticSource, TransportId, UserId};
use lapis_extensions::BoxFuture;

use super::codes::{FriendError, TRANSPORT_FAILED};
use super::dispatch::Outbox;
use super::inbox::Inbox;
use super::sidecar::Sidecar;
use crate::engine::Inner;
use crate::remote_registry::{key, locked};
use crate::user_documents::sink::NoSink;

/// A diagnostic only: several enabled extensions hold `friends`.
const TRANSPORT_CONFLICT: &str = "friends.transportConflict";

/// The running Services that hold `friends`, by their ids in lower case.
#[derive(Debug, Default)]
pub(super) struct Running {
    up: BTreeSet<String>,
    conflict_logged: bool,
}

/// The process of `extension`, a Service that holds `friends`, is ready.
pub(crate) fn up(inner: &Arc<Inner>, extension: &str) {
    let mut running = locked(&inner.friends.running);
    running.up.insert(key(extension));
    Inbox::start(inner);
    Outbox::start(inner);
    let sink = Arc::clone(&inner.friends.outbox);
    // The sink first: what sees a transport has somewhere to send.
    inner.documents.attach_sink(sink);
    let sidecar = Arc::new(Sidecar::new(inner));
    inner.friends.attach_transport(Some(sidecar));
    if running.up.len() > 1 && !std::mem::replace(&mut running.conflict_logged, true) {
        let carrier = running.up.first().cloned().unwrap_or_default();
        let message = format!("several extensions carry friend messages; {carrier} is used");
        let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Extension);
        let entry = crate::diagnostics::entry(level, source, TRANSPORT_CONFLICT, message, None);
        let log = Arc::clone(&inner.log);
        tokio::spawn(async move { log.record(vec![entry]).await });
    }
}

/// The process of `extension` is not running any more.
pub(crate) fn down(inner: &Inner, extension: &str) {
    let mut running = locked(&inner.friends.running);
    if running.up.remove(&key(extension)) && running.up.is_empty() {
        inner.friends.attach_transport(None);
        inner.documents.attach_sink(Arc::new(NoSink));
        inner.friends.inbox.disconnected();
    }
}

impl super::Friends {
    /// The extension that carries: the lowest id of those running.
    pub(super) fn carrier(&self) -> Option<String> {
        let running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.up.first().cloned()
    }
}

/// A message for one user's devices.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct FriendSend {
    pub user_id: UserId,
    /// The transports known when the message was built; possibly none.
    pub transports: Vec<TransportId>,
    pub message: Vec<u8>,
    pub ttl_seconds: Option<u32>,
}

/// The bytes are left out: a `hello` carries an invite's secret.
impl Debug for FriendSend {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FriendSend")
            .field("user_id", &self.user_id)
            .field("transports", &self.transports)
            .field("bytes", &self.message.len())
            .field("ttl_seconds", &self.ttl_seconds)
            .finish()
    }
}

pub(crate) trait FriendTransport: Send + Sync + Debug {
    /// `friend.pairStart`: the pairing string for an invite that lives `ttl_seconds`.
    fn pair_start(&self, ttl_seconds: u32) -> BoxFuture<'static, Result<String, FriendError>>;

    /// `friend.pairAccept`: pairs and returns the inviter's transport.
    fn pair_accept(&self, pairing: String) -> BoxFuture<'static, Result<TransportId, FriendError>>;

    /// `friend.forgetPeer`.
    fn forget_peer(&self, transport: TransportId) -> BoxFuture<'static, Result<(), FriendError>>;
}

/// Asks the transport to forget each of `transports`, once, on a task of its own with no lock
/// held. With no transport nothing is asked, now or later. Pairing waits until no forget is in
/// flight, so that one can't remove the peer that pairing just made.
pub(crate) fn depart(inner: &Arc<Inner>, transports: Vec<TransportId>) {
    let Some(transport) = inner.friends.transport() else {
        return;
    };
    let log = Arc::clone(&inner.log);
    let forgets = Arc::clone(&inner.friends.forgets);
    // Taken before the caller returns, unless a pairing runs: its forgets wait their turn.
    let permit = Arc::clone(&forgets).try_read_owned().ok();
    tokio::spawn(async move {
        let _permit = match permit {
            Some(permit) => permit,
            None => forgets.read_owned().await,
        };
        for id in transports {
            if let Err(error) = transport.forget_peer(id).await {
                let message = format!("a peer could not be forgotten: {error}");
                let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Engine);
                let entry =
                    crate::diagnostics::entry(level, source, TRANSPORT_FAILED, message, None);
                log.record(vec![entry]).await;
            }
        }
    });
}
