//! Local IPC between the engine and the games it runs: JSON-RPC 2.0, one object per line,
//! over a named pipe on Windows and a Unix socket elsewhere. Nothing listens on a network.
//!
//! [`bind`] takes the endpoint and [`Bound::serve`] starts answering on it. A connection
//! speaks for one run, proven by the token in its first message, and everything it sends is
//! bounded: line length, connections and request rate. The wire format is described in
//! `protocol/v1/lapis-ipc.md`, and its types are those of `lapis-ipc-types`.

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
#[path = "attribute_limit_tests.rs"]
mod attribute_limit_tests;

#[cfg(test)]
#[path = "notify_each_tests.rs"]
mod notify_each_tests;
#[cfg(test)]
#[path = "opening_tests.rs"]
mod opening_tests;

#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;

#[cfg(all(test, windows))]
#[path = "windows_close_tests.rs"]
mod windows_close_tests;

#[cfg(test)]
#[path = "doc_tests.rs"]
mod doc_tests;

#[cfg(test)]
#[path = "fuzz_tests.rs"]
mod fuzz_tests;

#[cfg(test)]
#[path = "fixture_tests.rs"]
mod fixture_tests;

pub use endpoint::{Bound, bind};
pub use error::{Error, Result};
pub use hub::Connected;
/// The wire types, so that a host needs only this crate.
pub use lapis_ipc_types as types;
pub use lapis_ipc_types::{PROTOCOL_MINOR, PROTOCOL_VERSION};
pub use protocol::{Admitted, ClientMessage, Notification, Refusal, Reply, Token};
pub use server::{HandlerFuture, IpcServer, RunHandler};
