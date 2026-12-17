//! `FakeLink`: the in-process transport of the tests. Every engine gets a port, whose sink
//! queues what the engine sends for the ports the audience names; `pump` delivers the queue
//! to each port's handler. Switches drop, duplicate, hold or reverse what is queued, and the
//! link counts what was sent by audience and kind. Own devices are the ports of one user;
//! friends are named with `befriend`.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use lapis_domain::{SignedEnvelope, UserId, Wire, parse_wire};

use super::link_helpers_tests::kind_of;
use super::peers::Peer;
use super::receive::receive;
use super::sink::{Audience, DocumentSink, Outbound};
use crate::LapisEngine;
use crate::user_identity::IdentityState;

/// A message that reached a port: who sent it, and the wire bytes.
#[derive(Debug, Clone)]
pub(crate) struct Delivery {
    pub from_user: UserId,
    pub from_device: String,
    pub bytes: Vec<u8>,
}

type Handler = Arc<dyn Fn(Delivery) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// What happens to what is sent from now on.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Switches {
    /// Nothing is queued.
    pub drop: bool,
    /// Everything is queued twice.
    pub duplicate: bool,
    /// `pump` delivers nothing until released.
    pub hold: bool,
    /// `pump` delivers the queue last to first.
    pub reverse: bool,
}

struct Port {
    user: UserId,
    device: String,
    handler: Option<Handler>,
    received: Vec<Vec<u8>>,
}

#[derive(Default)]
struct State {
    ports: Vec<Port>,
    /// `(of, friend)`: `friend` is a friend of `of`.
    friends: Vec<(UserId, UserId)>,
    queue: Vec<(usize, Delivery)>,
    switches: Switches,
    sent: Vec<(Audience, String)>,
}

#[derive(Default)]
pub(crate) struct FakeLink {
    state: Mutex<State>,
}

impl std::fmt::Debug for FakeLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeLink").finish_non_exhaustive()
    }
}

/// The sink of one port.
#[derive(Debug)]
struct PortSink {
    link: Arc<FakeLink>,
    index: usize,
}

impl DocumentSink for PortSink {
    fn send(&self, out: Outbound) {
        self.link.route(self.index, out);
    }
}

impl FakeLink {
    pub(crate) fn new() -> Arc<Self> {
        Arc::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// A port for a device of `user`; its sink goes to `Documents::attach_sink`.
    pub(crate) fn port(
        self: &Arc<Self>,
        user: UserId,
        device: &str,
    ) -> (usize, Arc<dyn DocumentSink>) {
        let mut state = self.lock();
        state.ports.push(Port {
            user,
            device: device.to_owned(),
            handler: None,
            received: Vec::new(),
        });
        let index = state.ports.len() - 1;
        let sink = PortSink {
            link: Arc::clone(self),
            index,
        };
        (index, Arc::new(sink))
    }

    /// Opens a port for the ready identity of `engine` and attaches its sink; what the
    /// port is given goes into the engine's `receive`.
    pub(crate) async fn attach(self: &Arc<Self>, engine: &LapisEngine) -> usize {
        let Ok(IdentityState::Ready {
            user_id, device_id, ..
        }) = engine.identity().await
        else {
            panic!("the engine has no identity");
        };
        let (index, sink) = self.port(user_id, &device_id);
        engine.shared().documents.attach_sink(sink);
        let handler_engine = engine.clone();
        self.lock().ports[index].handler = Some(Arc::new(move |delivery| {
            let engine = handler_engine.clone();
            Box::pin(async move { take_in(&engine, delivery).await })
        }));
        index
    }

    /// `friend` is a friend of `of`: what `of` sends to its friends reaches `friend`'s ports.
    pub(crate) fn befriend(&self, of: &UserId, friend: &UserId) {
        self.lock().friends.push((of.clone(), friend.clone()));
    }

    pub(crate) fn set_switches(&self, switches: Switches) {
        self.lock().switches = switches;
    }

    fn route(&self, from: usize, out: Outbound) {
        let mut state = self.lock();
        let kind = kind_of(&out.message);
        state.sent.push((out.audience.clone(), kind));
        if state.switches.drop {
            return;
        }
        let sender = &state.ports[from];
        let delivery = Delivery {
            from_user: sender.user.clone(),
            from_device: sender.device.clone(),
            bytes: out.message,
        };
        let targets: Vec<usize> = state
            .ports
            .iter()
            .enumerate()
            .filter(|(index, port)| {
                *index != from
                    && match &out.audience {
                        Audience::OwnDevices => port.user == delivery.from_user,
                        Audience::User(user) => port.user == *user,
                        Audience::Friends => state
                            .friends
                            .iter()
                            .any(|(of, friend)| *of == delivery.from_user && *friend == port.user),
                    }
            })
            .map(|(index, _)| index)
            .collect();
        let copies = if state.switches.duplicate { 2 } else { 1 };
        for target in targets {
            for _ in 0..copies {
                state.queue.push((target, delivery.clone()));
            }
        }
    }

    /// Delivers the queue to the ports, unless held; true when anything was delivered.
    pub(crate) async fn pump(&self) -> bool {
        let (mut batch, handlers) = {
            let mut state = self.lock();
            if state.switches.hold || state.queue.is_empty() {
                return false;
            }
            let batch = std::mem::take(&mut state.queue);
            let handlers: BTreeMap<usize, Option<Handler>> = state
                .ports
                .iter()
                .enumerate()
                .map(|(index, port)| (index, port.handler.clone()))
                .collect();
            (batch, handlers)
        };
        if self.lock().switches.reverse {
            batch.reverse();
        }
        for (target, delivery) in batch {
            self.lock().ports[target]
                .received
                .push(delivery.bytes.clone());
            if let Some(Some(handler)) = handlers.get(&target) {
                handler(delivery).await;
            }
        }
        true
    }

    /// What a port was given, oldest first.
    pub(crate) fn received(&self, port: usize) -> Vec<Vec<u8>> {
        self.lock().ports[port].received.clone()
    }

    /// The envelopes of one kind a port was given.
    pub(crate) fn envelopes(&self, port: usize, kind: &str) -> Vec<SignedEnvelope> {
        self.received(port)
            .iter()
            .filter_map(|bytes| match parse_wire(bytes) {
                Ok(Wire::Envelope(envelope)) if envelope.kind == kind => Some(envelope),
                _ => None,
            })
            .collect()
    }

    /// How many messages of `kind` were sent to `audience`, whatever became of them.
    pub(crate) fn sent_count(&self, audience: &Audience, kind: &str) -> usize {
        let state = self.lock();
        state
            .sent
            .iter()
            .filter(|(a, k)| a == audience && k == kind)
            .count()
    }

    /// Every (audience, kind) pair sent so far.
    pub(crate) fn sent_kinds(&self) -> Vec<(Audience, String)> {
        self.lock().sent.clone()
    }
}

async fn take_in(engine: &LapisEngine, delivery: Delivery) {
    let inner = engine.shared();
    let from = Peer {
        user_id: Some(delivery.from_user),
        device_id: Some(delivery.from_device),
    };
    // A refusal is the pipeline's business; the tests read what was stored.
    let _ = receive(&inner, from, &delivery.bytes).await;
}

pub(crate) use super::link_helpers_tests::{
    Recorder, at, envelope_of, first_publication, kind_of_message, seed_game,
};
