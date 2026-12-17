//! Engines of different users joined by a transport that is also their sink. Nothing is
//! carried until a test says so, and each side maps a transport to a user as the inbox does:
//! from the certificates it holds.

use std::sync::{Arc, Mutex};

use lapis_domain::{FriendState, SignedEnvelope, TransportId, UserId};
use lapis_extensions::BoxFuture;

use super::codes::FriendError;
use super::inbound;
use super::records::{certificates, load, load_all, state_of, transports};
use super::support_tests::{tid, view};
use super::transport::FriendTransport;
use crate::test_remote::settle;
use crate::user_documents::peers::Peer;
use crate::user_documents::sink::{Audience, DocumentSink, Outbound};
use crate::user_identity::test_support::{Dev, TestClock};
use crate::user_identity::transport::apply_transport_ids;

/// The sidecar and the sink of one side: keeps what it is given until the test carries it.
#[derive(Debug)]
pub(super) struct Port {
    name: String,
    queued: Mutex<Vec<Outbound>>,
    pub forgotten: Mutex<Vec<String>>,
    /// Makes `forgetPeer` fail.
    pub fails: std::sync::atomic::AtomicBool,
    /// Makes `pairAccept` answer that the other side refused.
    pub rejects: std::sync::atomic::AtomicBool,
}

impl Port {
    /// One that keeps what it is given, forgets what it is asked to and pairs as `name`.
    pub(super) fn named(name: &str) -> Arc<Self> {
        Arc::new(Self {
            name: name.to_owned(),
            queued: Mutex::default(),
            forgotten: Mutex::default(),
            fails: false.into(),
            rejects: false.into(),
        })
    }

    /// Makes it the transport and the sink of `dev`.
    pub(super) fn attach_to(self: &Arc<Self>, dev: &Dev) {
        let inner = dev.engine.shared();
        inner.documents.attach_sink(self.clone());
        inner.friends.attach_transport(Some(self.clone()));
    }
}

impl DocumentSink for Port {
    fn send(&self, out: Outbound) {
        self.queued.lock().unwrap().push(out);
    }
}

impl FriendTransport for Port {
    fn forget_peer(&self, transport: TransportId) -> BoxFuture<'static, Result<(), FriendError>> {
        self.forgotten.lock().unwrap().push(transport.id);
        let fails = self.fails.load(std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move {
            if fails {
                return Err(FriendError::TransportFailed {
                    code: "sidecar.error".to_owned(),
                    retryable: true,
                });
            }
            Ok(())
        })
    }

    fn pair_start(&self, _ttl: u32) -> BoxFuture<'static, Result<String, FriendError>> {
        let pairing = format!("pair:{}", self.name);
        Box::pin(async { Ok(pairing) })
    }

    fn pair_accept(&self, pairing: String) -> BoxFuture<'static, Result<TransportId, FriendError>> {
        let rejected = self.rejects.load(std::sync::atomic::Ordering::SeqCst);
        let found = pairing.strip_prefix("pair:").filter(|_| !rejected).map(tid);
        Box::pin(async move {
            found.ok_or(FriendError::TransportFailed {
                code: "friends.pair-rejected".to_owned(),
                retryable: false,
            })
        })
    }
}

/// One user on one device, whose transport has the device's name.
pub(super) struct Side {
    pub dev: Dev,
    pub port: Arc<Port>,
    pub name: &'static str,
}

impl Side {
    pub(super) async fn new(name: &'static str, clock: &Arc<TestClock>) -> Self {
        let shared = Arc::clone(clock);
        let dev = Dev::with(|config| config.clock = shared).await;
        dev.engine.create_identity().await.unwrap();
        let inner = dev.engine.shared();
        apply_transport_ids(&inner, vec![tid(name)]).await.unwrap();
        let port = Port::named(name);
        port.attach_to(&dev);
        Self { dev, port, name }
    }

    pub(super) fn user(&self) -> UserId {
        view(&self.dev).user_id
    }

    /// What was sent since the last call, once nothing is at work.
    pub(super) async fn take(&self) -> Vec<Outbound> {
        settle().await;
        std::mem::take(&mut *self.port.queued.lock().unwrap())
    }
}

pub(super) fn kind_of(message: &[u8]) -> String {
    let envelope: SignedEnvelope = serde_json::from_slice(message).unwrap();
    envelope.kind
}

/// What one side was handed.
#[derive(Debug)]
pub(super) struct Carried {
    pub kind: String,
}

/// Hands `out` of `from` to `to`, whoever it is addressed to.
pub(super) async fn hand(from: &Side, to: &Side, out: Outbound) -> Carried {
    let inner = to.dev.engine.shared();
    let via = tid(from.name);
    let peer = load_all(&inner.store)
        .unwrap()
        .into_iter()
        .find_map(|record| {
            let held = certificates(&inner.store, &record).unwrap();
            let device = held.into_iter().find(|c| c.transport_ids.contains(&via))?;
            Some(Peer {
                user_id: Some(record.user_id),
                device_id: Some(device.device_id),
            })
        })
        .unwrap_or_default();
    let _ = inbound::take(&inner, peer, Some(via), &out.message).await;
    let kind = kind_of(&out.message);
    Carried { kind }
}

/// Whether `out` of `from` is for `to`. A message for one user must have somewhere to go.
pub(super) fn addressed(from: &Side, to: &Side, out: &Outbound) -> bool {
    let store = &from.dev.engine.shared().store;
    let user = to.user();
    match &out.audience {
        Audience::User(named) if *named == user => {
            let record = load(store, named).unwrap();
            let mut known = record.map_or_else(Vec::new, |r| transports(store, &r).unwrap());
            if known.is_empty() {
                known.clone_from(&out.reach);
            }
            assert!(known.contains(&tid(to.name)), "nowhere to send to");
            true
        }
        Audience::User(_) => false,
        Audience::Friends => state_of(store, &user).unwrap() == Some(FriendState::Friend),
    }
}

/// Carries what both sides have to say until neither has more.
pub(super) async fn pump(a: &Side, b: &Side) -> Vec<Carried> {
    let mut carried = Vec::new();
    loop {
        let (from_a, from_b) = (a.take().await, b.take().await);
        if from_a.is_empty() && from_b.is_empty() {
            return carried;
        }
        for (from, to, queue) in [(a, b, from_a), (b, a, from_b)] {
            for out in queue {
                if addressed(from, to, &out) {
                    carried.push(hand(from, to, out).await);
                }
            }
        }
    }
}

/// `b` accepts a new invite of `a`; nothing is carried yet.
pub(super) async fn invite(a: &Side, b: &Side) -> String {
    let made = a.dev.engine.create_invite(3600).await.unwrap();
    let inviter = b.dev.engine.accept_invite(&made.text).await.unwrap();
    assert_eq!(inviter, a.user());
    made.text
}
