//! Why a call or a channel ended.

use std::fmt;

use crate::daemon_wire::CallFailure;

/// Why a call did not return a result.
#[derive(Debug, Clone, PartialEq)]
pub enum CallError {
    /// The process is not running or its channel closed before the answer.
    NotRunning,
    /// No answer within the limit; `$/cancel` was sent.
    Timeout,
    /// The sidecar answered `-32601`: it does not implement the method.
    Unsupported,
    /// The sidecar answered with an error.
    Failed(CallFailure),
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRunning => f.write_str("the extension is not running"),
            Self::Timeout => f.write_str("the extension did not answer in time"),
            Self::Unsupported => f.write_str("the extension does not implement the method"),
            Self::Failed(failure) => write!(f, "the extension failed: {}", failure.code),
        }
    }
}

impl std::error::Error for CallError {}

/// How a channel ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelEnd {
    /// The sidecar closed stdout, or stdin could not be written.
    Closed,
    /// The sidecar broke the protocol; the process is to be killed.
    ProtocolBroken(String),
}
