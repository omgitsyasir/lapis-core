//! Another user, a transport that records and a sink that keeps, for the friend tests.

use std::sync::{Arc, Mutex};

use lapis_domain::{
    FriendField, FriendState, SignedEnvelope, TransportId, UserId, base64url_encode,
    encode_envelope,
};
use lapis_extensions::BoxFuture;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};

use super::codes::FriendError;
use super::records::{FriendRecord, load};
use super::transport::FriendTransport;
use crate::user_documents::codes::DocumentError;
use crate::user_documents::peers::{Peer, register_peer};
use crate::user_documents::receive::{Received, receive};
use crate::user_documents::sink::{DocumentSink, Outbound};
use crate::user_identity::keys::{UserKey, new_serial};
use crate::user_identity::test_support::{Dev, TestClock};
use crate::user_identity::view::IdentityView;
use crate::{EngineError, EngineEvent, LapisEngine};

pub(super) async fn ready() -> (Dev, Arc<TestClock>) {
    let clock = TestClock::new();
    let shared = Arc::clone(&clock);
    let dev = Dev::with(|config| config.clock = shared).await;
    dev.engine.create_identity().await.unwrap();
    (dev, clock)
}

pub(super) fn tid(id: &str) -> TransportId {
    TransportId {
        kind: "server".to_owned(),
        id: id.to_owned(),
    }
}

/// Another user with a key of their own.
pub(super) struct Other {
    pub key: UserKey,
    pub id: UserId,
}

impl Other {
    pub(super) fn new() -> Self {
        let key = UserKey::generate().unwrap();
        Self {
            id: key.user_id(),
            key,
        }
    }

    pub(super) fn certificate(&self, device: &str, ids: &[&str], at_ms: u64) -> SignedEnvelope {
        let ids = ids.iter().map(|id| tid(id)).collect();
        let serial = new_serial().unwrap();
        self.key
            .certify(device, ids, &serial, at_ms as i64)
            .unwrap()
    }

    /// Writes the certificate of a `hello` from `device`, whose transport has its name.
    pub(super) fn hold_certificate(&self, dev: &Dev, device: &str) {
        let certificate = json!(self.certificate(device, &[device], 1));
        let change = [(FriendField::Certificate, Some(certificate))];
        let store = &dev.engine.shared().store;
        store.write_friend_fields(&self.id, &change).unwrap();
    }

    /// Known at `dev` as a peer with a record in `state`.
    pub(super) fn add(&self, dev: &Dev, state: FriendState, devices: &[(&str, &[&str])]) {
        self.add_to(&dev.engine, state, devices);
    }

    pub(super) fn add_to(
        &self,
        engine: &LapisEngine,
        state: FriendState,
        devices: &[(&str, &[&str])],
    ) {
        register_peer(&engine.shared(), &self.id, &self.key.public()).unwrap();
        let public_key = base64url_encode(&self.key.public());
        let stands = match state {
            FriendState::Blocked => (FriendField::Blocked, Some(json!(true))),
            state => (FriendField::State, Some(json!(state))),
        };
        let mut changes = vec![
            (FriendField::PublicKey, Some(json!(public_key))),
            stands,
            (FriendField::AddedAtMs, Some(json!(1000))),
        ];
        // One install is one identity: one certificate, with every id the test names.
        if let Some((device, _)) = devices.first() {
            let ids: Vec<&str> = devices
                .iter()
                .flat_map(|(_, ids)| ids.iter().copied())
                .collect();
            let certificate = json!(self.certificate(device, &ids, 1));
            changes.push((FriendField::Certificate, Some(certificate)));
        }
        let store = &engine.shared().store;
        store.write_friend_fields(&self.id, &changes).unwrap();
    }

    pub(super) fn register(&self, dev: &Dev) {
        register_peer(&dev.engine.shared(), &self.id, &self.key.public()).unwrap();
    }

    pub(super) fn wire(&self, kind: &str, payload: &[u8]) -> Vec<u8> {
        encode_envelope(&self.key.sign_envelope(kind, payload).unwrap()).unwrap()
    }

    pub(super) async fn send(&self, dev: &Dev, bytes: &[u8]) -> Result<Received, DocumentError> {
        let peer = Peer {
            user_id: Some(self.id.clone()),
            device_id: None,
        };
        receive(&dev.engine.shared(), peer, bytes).await
    }
}

pub(super) fn view(dev: &Dev) -> IdentityView {
    IdentityView::load(
        &dev.engine.shared().store,
        &*dev.engine.shared().identity.secrets,
    )
    .unwrap()
    .unwrap()
}

pub(super) fn record(dev: &Dev, user: &UserId) -> Option<FriendRecord> {
    load(&dev.engine.shared().store, user).unwrap()
}

pub(super) fn code(error: EngineError) -> (String, Value) {
    (error.code.to_string(), error.data.unwrap_or(Value::Null))
}

pub(super) fn drain(events: &mut broadcast::Receiver<EngineEvent>) -> Vec<EngineEvent> {
    std::iter::from_fn(|| events.try_recv().ok()).collect()
}

/// A sink that keeps what it is given.
#[derive(Debug, Default)]
pub(super) struct Kept(Mutex<Vec<Outbound>>);

impl Kept {
    pub(super) fn attach(dev: &Dev) -> Arc<Self> {
        let kept = Arc::new(Self::default());
        dev.engine.shared().documents.attach_sink(kept.clone());
        kept
    }

    /// The signed envelopes of `kind` sent so far.
    pub(super) fn of(&self, kind: &str) -> Vec<(Outbound, SignedEnvelope)> {
        let held = self.0.lock().unwrap();
        held.iter()
            .filter_map(|out| {
                let envelope: SignedEnvelope = serde_json::from_slice(&out.message).ok()?;
                (envelope.kind == kind).then(|| (out.clone(), envelope))
            })
            .collect()
    }
}

impl DocumentSink for Kept {
    fn send(&self, out: Outbound) {
        self.0.lock().unwrap().push(out);
    }
}

/// A sidecar that tells what was asked of it, in order.
#[derive(Debug)]
pub(super) struct Fake {
    calls: mpsc::UnboundedSender<String>,
}

impl Fake {
    pub(super) fn attach(dev: &Dev) -> (Arc<Self>, mpsc::UnboundedReceiver<String>) {
        Self::attach_to(&dev.engine)
    }

    pub(super) fn attach_to(engine: &LapisEngine) -> (Arc<Self>, mpsc::UnboundedReceiver<String>) {
        let (calls, heard) = mpsc::unbounded_channel();
        let fake = Arc::new(Self { calls });
        let shared = engine.shared();
        shared.friends.attach_transport(Some(fake.clone()));
        (fake, heard)
    }
}

impl FriendTransport for Fake {
    fn pair_start(&self, _ttl: u32) -> BoxFuture<'static, Result<String, FriendError>> {
        Box::pin(async { Err(FriendError::NoTransport) })
    }

    fn pair_accept(&self, _: String) -> BoxFuture<'static, Result<TransportId, FriendError>> {
        Box::pin(async { Err(FriendError::NoTransport) })
    }

    fn forget_peer(&self, transport: TransportId) -> BoxFuture<'static, Result<(), FriendError>> {
        let _ = self.calls.send(format!("forget {}", transport.id));
        Box::pin(async { Ok(()) })
    }
}

/// The next call the fake heard; fails the test rather than hang.
pub(super) async fn next(heard: &mut mpsc::UnboundedReceiver<String>) -> String {
    let wait = std::time::Duration::from_secs(20);
    let call = tokio::time::timeout(wait, heard.recv()).await;
    call.expect("a call in time").expect("the fake lives")
}
