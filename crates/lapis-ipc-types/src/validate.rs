//! The stateless checks of a message's params.

use std::error::Error;
use std::fmt;

/// Why params are refused; the engine answers it as `-32602`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invalid {
    /// The member at fault, as it is spelled on the wire.
    pub member: &'static str,
    /// What is wrong with it.
    pub reason: &'static str,
}

impl Invalid {
    pub const fn new(member: &'static str, reason: &'static str) -> Self {
        Self { member, reason }
    }
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "'{}' {}", self.member, self.reason)
    }
}

impl Error for Invalid {}

/// Params that can be checked without knowing the run.
pub trait Validate {
    /// Checks the bounds and normalises in place (a `platform` is lower-cased).
    fn validate(&mut self) -> Result<(), Invalid>;
}

/// At most `max` bytes.
pub(crate) fn bounded(member: &'static str, text: Option<&str>, max: usize) -> Result<(), Invalid> {
    match text {
        Some(text) if text.len() > max => Err(Invalid::new(member, "is too long")),
        _ => Ok(()),
    }
}
