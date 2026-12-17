//! Friends (`protocol/v1/lapis-identity.md` §16): the records kept on this device, the tokens
//! between two users and the calls a host makes. Since 0.1.0-beta.12.
//!
//! Every write of a record happens under [`Friends::lock`], taken after the identity lock when
//! both are needed and never held across a call of the transport.

use std::sync::{Arc, Mutex, PoisonError, RwLock};

use self::transport::FriendTransport;

mod api;
mod audience;
mod claims;
pub(crate) mod codes;
mod contact;
mod dispatch;
mod dto;
pub(crate) mod gate;
mod hello;
mod hello_in;
pub(crate) mod inbound;
pub(crate) mod inbox;
mod invite_api;
mod invite_text;
pub(crate) mod invites;
mod mapping;
pub(crate) mod records;
mod removal;
mod replay;
mod send_result;
pub(crate) mod settings;
mod sidecar;
pub(crate) mod tokens;
pub(crate) mod transport;
mod watch;

pub use dto::{FriendChange, FriendDeviceDto, FriendDto, InviteDto, OpenInviteDto};
pub use settings::{FriendSettings, FriendSettingsInput};

#[cfg(test)]
#[path = "claims_tests.rs"]
mod claims_tests;
#[cfg(test)]
#[path = "contact_purge_tests.rs"]
mod contact_purge_tests;
#[cfg(test)]
#[path = "contact_sidecar_tests.rs"]
mod contact_sidecar_tests;
#[cfg(test)]
#[path = "contact_tests.rs"]
mod contact_tests;
#[cfg(test)]
#[path = "dispatch_tests.rs"]
mod dispatch_tests;
#[cfg(test)]
#[path = "fixture_tests.rs"]
mod fixture_tests;
#[cfg(test)]
#[path = "hello_refusal_tests.rs"]
mod hello_refusal_tests;
#[cfg(test)]
#[path = "hello_tests.rs"]
mod hello_tests;
#[cfg(test)]
#[path = "invite_tests.rs"]
mod invite_tests;
#[cfg(test)]
#[path = "net_tests.rs"]
mod net_tests;
#[cfg(test)]
#[path = "notice_tests.rs"]
mod notice_tests;
#[cfg(test)]
#[path = "pairing_tests.rs"]
mod pairing_tests;
#[cfg(test)]
#[path = "replay_tests.rs"]
mod replay_tests;
#[cfg(test)]
#[path = "send_result_tests.rs"]
mod send_result_tests;
#[cfg(test)]
#[path = "sidecar_tests.rs"]
mod sidecar_tests;
#[cfg(test)]
#[path = "support_tests.rs"]
mod support_tests;
#[cfg(test)]
#[path = "wire_tests.rs"]
mod wire_tests;

/// The runtime of the friends.
#[derive(Debug, Default)]
pub(crate) struct Friends {
    pub lock: tokio::sync::Mutex<()>,
    /// What reaches the sidecar; none until one is up.
    transport: RwLock<Option<Arc<dyn FriendTransport>>>,
    /// The running Services that hold `friends`.
    running: Mutex<transport::Running>,
    /// What waits for the sidecar.
    outbox: Arc<dispatch::Outbox>,
    /// What the sidecar said, waiting to be taken in.
    inbox: Arc<inbox::Inbox>,
    /// The `hello`s sent and taken lately.
    hellos: replay::Hellos,
    /// Held shared while a forget is in flight and alone while pairing.
    forgets: Arc<tokio::sync::RwLock<()>>,
    /// Who is online and what was reached.
    contacts: Arc<contact::Contacts>,
    /// The failed sends, for the log.
    failures: send_result::Failures,
}

impl Friends {
    /// Installs the transport, or none once no sidecar carries.
    pub(crate) fn attach_transport(&self, transport: Option<Arc<dyn FriendTransport>>) {
        let mut held = self
            .transport
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *held = transport;
    }

    fn transport(&self) -> Option<Arc<dyn FriendTransport>> {
        let held = self.transport.read();
        held.unwrap_or_else(PoisonError::into_inner).clone()
    }
}
