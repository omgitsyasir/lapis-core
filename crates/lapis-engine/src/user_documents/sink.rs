//! Where the engine hands what it publishes (`protocol/v1/lapis-identity.md` §13.1): the seam
//! that P9-core-03 fills with the sidecar-backed transport. The engine builds, signs and
//! checks every message; the sink only carries it. Since 0.1.0-beta.11.

use std::fmt::{Debug, Formatter, Result};

use lapis_domain::{TransportId, UserId};

/// Who a message is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Audience {
    /// Every friend: the profile, its avatar chunks, the presence and the stats.
    Friends,
    /// The devices of one user: a relay request, an answer.
    User(UserId),
}

/// One message to deliver: complete wire bytes, never over 46 KiB.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Outbound {
    pub audience: Audience,
    pub message: Vec<u8>,
    /// How long a transport may hold it for a device that is not there; `None`: not at all
    /// beyond what the transport does itself.
    pub ttl_seconds: Option<u32>,
    /// For [`Audience::User`]: the transports to use when the user's record names none, as
    /// right after an invite was accepted.
    pub reach: Vec<TransportId>,
}

/// The bytes are left out: a `hello` carries an invite's secret.
impl Debug for Outbound {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.debug_struct("Outbound")
            .field("audience", &self.audience)
            .field("bytes", &self.message.len())
            .field("ttl_seconds", &self.ttl_seconds)
            .finish_non_exhaustive()
    }
}

/// What carries the messages. `send` never blocks and never fails the caller: a message that
/// cannot be delivered is the transport's to retry or drop.
pub(crate) trait DocumentSink: Send + Sync + Debug {
    fn send(&self, out: Outbound);
}

/// The sink of an engine nobody attached a transport to: documents are built, signed and
/// visible in `my_documents`, and nothing is sent.
#[derive(Debug, Default)]
pub(crate) struct NoSink;

impl DocumentSink for NoSink {
    fn send(&self, _out: Outbound) {}
}
