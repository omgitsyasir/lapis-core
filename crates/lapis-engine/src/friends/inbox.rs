//! The `friend.*` notifications of the carrying sidecar (`protocol/v1/lapis-identity.md`
//! §16.7): at most [`INBOX_CAP`] wait and one task takes them in, in order. They are never
//! host events. Messages are not logged.

use std::collections::{BTreeSet, VecDeque};
use std::fmt::{Debug, Formatter, Result};
use std::sync::{Arc, Mutex, Weak};

use lapis_domain::{
    DiagnosticLevel, DiagnosticSource, TransportId, Wire, parse_wire, transport_base64_decode,
};
use serde_json::Value;
use tokio::sync::{Notify, oneshot, watch};

use super::{contact, inbound, mapping};
use crate::engine::Inner;
use crate::remote_codes::NOTIFICATION_DROPPED;
use crate::remote_registry::{key, locked};
use crate::sync_effects::blocking;
use crate::user_identity::transport::apply_transport_ids;

/// The most notifications that wait; one more is dropped.
pub(super) const INBOX_CAP: usize = 256;

pub(super) enum Note {
    Received {
        via: TransportId,
        message: Vec<u8>,
    },
    TransportIds(Vec<TransportId>),
    PeerSeen {
        transport: TransportId,
        online: bool,
    },
    /// The sidecar stopped: nothing it said is connected any more.
    Disconnected,
    /// Told once everything before it was taken in.
    Settled(oneshot::Sender<()>),
}

/// The bytes are left out: a `hello` carries an invite's secret.
impl Debug for Note {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::Received { message, .. } => write!(f, "Received({} bytes)", message.len()),
            Self::TransportIds(ids) => write!(f, "TransportIds({})", ids.len()),
            Self::PeerSeen { online, .. } => write!(f, "PeerSeen({online})"),
            Self::Disconnected => f.write_str("Disconnected"),
            Self::Settled(_) => f.write_str("Settled"),
        }
    }
}

#[derive(Debug, Default)]
struct State {
    notes: VecDeque<Note>,
    full_reported: bool,
    /// Extensions whose `friend.*` was ignored, said once each.
    strangers: BTreeSet<String>,
    started: bool,
    closed: bool,
}

#[derive(Debug, Default)]
pub(super) struct Inbox {
    state: Mutex<State>,
    wake: Notify,
}

fn member<T: serde::de::DeserializeOwned>(params: &mut Value, name: &str) -> Option<T> {
    serde_json::from_value(params.get_mut(name)?.take()).ok()
}

/// What `method` says, when it is one core takes in and it reads.
pub(super) fn read(method: &str, mut params: Value) -> Option<Note> {
    match method {
        "friend.received" => {
            let via = member(&mut params, "transport")?;
            // Also the size cap: what does not decode within it is not kept.
            let message = transport_base64_decode(params.get("message")?.as_str()?).ok()?;
            Some(Note::Received { via, message })
        }
        "friend.peerSeen" => Some(Note::PeerSeen {
            transport: member(&mut params, "transport")?,
            online: member(&mut params, "online")?,
        }),
        "friend.transportIds" => Some(Note::TransportIds(member(&mut params, "ids")?)),
        _ => None,
    }
}

fn warn(inner: &Arc<Inner>, code: &str, message: String) {
    let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Extension);
    let entry = crate::diagnostics::entry(level, source, code, message, None);
    let log = Arc::clone(&inner.log);
    tokio::spawn(async move { log.record(vec![entry]).await });
}

/// A `friend.*` notification of a `Service`. Only one that holds `friends` and that no lower
/// id carries for is heard. Returns at once.
pub(crate) fn intercept(
    inner: &Arc<Inner>,
    extension: &str,
    friends: bool,
    method: &str,
    params: Value,
) {
    let inbox = &inner.friends.inbox;
    let carrier = inner.friends.carrier();
    if !friends || carrier.is_some_and(|carrier| carrier < key(extension)) {
        if locked(&inbox.state).strangers.insert(key(extension)) {
            let message =
                format!("extension {extension} does not carry friend messages; its are ignored");
            warn(inner, NOTIFICATION_DROPPED, message);
        }
        return;
    }
    let Some(note) = read(method, params) else {
        return;
    };
    let mut state = locked(&inbox.state);
    if state.closed {
        return;
    }
    if state.notes.len() >= INBOX_CAP {
        if !std::mem::replace(&mut state.full_reported, true) {
            let message = format!("messages of {extension} were dropped: too many are waiting");
            warn(inner, NOTIFICATION_DROPPED, message);
        }
        return;
    }
    state.notes.push_back(note);
    drop(state);
    inbox.wake.notify_one();
}

impl Inbox {
    /// Starts the task that takes in, once. It ends with the engine.
    pub(super) fn start(inner: &Arc<Inner>) {
        let inbox = Arc::clone(&inner.friends.inbox);
        if !std::mem::replace(&mut locked(&inbox.state).started, true) {
            let stop = inner.stopping.subscribe();
            tokio::spawn(run(inbox, Arc::downgrade(inner), stop));
        }
    }

    /// Queued behind what the sidecar said, so that none of it outlives the sidecar. Not
    /// held to the cap.
    pub(super) fn disconnected(&self) {
        {
            let mut state = locked(&self.state);
            if !state.started || state.closed {
                return;
            }
            state.notes.push_back(Note::Disconnected);
        }
        self.wake.notify_one();
    }

    /// Ends once everything that came before this call was taken in.
    pub(super) async fn settled(&self) {
        let (told, done) = oneshot::channel();
        {
            let mut state = locked(&self.state);
            if !state.started || state.closed {
                return;
            }
            state.notes.push_back(Note::Settled(told));
        }
        self.wake.notify_one();
        // Dropped unsent when the engine closes.
        let _ = done.await;
    }

    fn next(&self) -> Option<Note> {
        let mut state = locked(&self.state);
        let note = state.notes.pop_front();
        if state.notes.is_empty() {
            state.full_reported = false;
        }
        note
    }

    fn close(&self) {
        let mut state = locked(&self.state);
        state.closed = true;
        state.notes.clear();
    }
}

/// One message from a transport; a refused one is not answered.
async fn received(inner: &Arc<Inner>, via: TransportId, message: Vec<u8>) {
    let signer = match parse_wire(&message) {
        Ok(Wire::Envelope(envelope)) => Some(envelope.user_id),
        _ => None,
    };
    let from = via.clone();
    let peer = blocking(inner, move |inner| {
        Ok(mapping::peer_of(inner, &from, signer.as_ref())?)
    });
    let Ok(peer) = peer.await else {
        return;
    };
    // A refused message is not answered.
    let _ = inbound::take(inner, peer, Some(via), &message).await;
}

async fn take(inner: &Arc<Inner>, note: Note) {
    match note {
        Note::Received { via, message } => received(inner, via, message).await,
        Note::TransportIds(ids) => {
            if let Err(error) = apply_transport_ids(inner, ids).await {
                let message = format!("transport ids were not taken: {}", error.message);
                warn(inner, error.code, message);
            }
        }
        Note::PeerSeen { transport, online } => {
            contact::peer_seen(inner, transport, online).await;
        }
        Note::Disconnected => inner.friends.contacts.disconnected(),
        Note::Settled(told) => drop(told.send(())),
    }
}

async fn run(inbox: Arc<Inbox>, inner: Weak<Inner>, mut stop: watch::Receiver<bool>) {
    let stopped = async move {
        // An engine dropped without shutdown ends the wait too.
        let _ = stop.wait_for(|stop| *stop).await;
    };
    tokio::pin!(stopped);
    loop {
        while let Some(note) = inbox.next() {
            // Shutdown waits for the one under way and takes no other.
            let Some(inner) = inner.upgrade() else {
                return inbox.close();
            };
            let Ok(_open) = inner.enter() else {
                return inbox.close();
            };
            take(&inner, note).await;
        }
        tokio::select! {
            () = inbox.wake.notified() => {}
            () = &mut stopped => break,
        }
    }
    inbox.close();
}
