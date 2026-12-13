//! Local IPC between the engine and the games it runs: JSON-RPC 2.0, one object per line,
//! over a named pipe on Windows and a Unix socket elsewhere. Nothing listens on a network.
//!
//! [`bind`] takes the endpoint and [`Bound::serve`] starts answering on it. A connection
//! speaks for one run, proven by the token in its first message, and everything it sends is
//! bounded: line length, connections and request rate. The wire format is described in
//! `protocol/v1/lapis-ipc.md`.

mod connection;
mod endpoint;
mod error;
mod frame;
mod hub;
mod limit;
mod parse;
mod protocol;
mod server;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;

#[cfg(test)]
#[path = "doc_tests.rs"]
mod doc_tests;

#[cfg(test)]
#[path = "fuzz_tests.rs"]
mod fuzz_tests;

pub use endpoint::{Bound, bind};
pub use error::{Error, Result};
pub use protocol::{
    AchievementDetails, AchievementReport, ClientMessage, Notification, PROTOCOL_VERSION, Refusal,
    Reply, RichPresence, Token, UserIdentity,
};
pub use server::{HandlerFuture, IpcServer, RunHandler};
