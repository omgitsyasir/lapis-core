//! Taking the endpoint games connect to.

#[cfg(unix)]
pub(crate) use crate::unix::{Listener, Stream, flusher};
#[cfg(windows)]
pub(crate) use crate::windows::{Listener, Stream, flusher};
use crate::{Error, Result};

const MAX_NAME: usize = 64;

/// An endpoint this process holds and doesn't answer on yet: [`serve`](Bound::serve) does.
/// Dropping it lets go of the endpoint.
#[derive(Debug)]
pub struct Bound {
    pub(crate) listener: Listener,
    endpoint: String,
}

impl Bound {
    /// What a game connects to: the pipe's name on Windows, the socket's path elsewhere.
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }
}

/// Takes the endpoint called `name`, hex digits chosen by the caller and kept, so that a
/// game finds a restarted engine again. Call inside a tokio runtime.
pub async fn bind(name: &str) -> Result<Bound> {
    let hex = name.bytes().all(|b| b.is_ascii_hexdigit());
    if !(1..=MAX_NAME).contains(&name.len()) || !hex {
        return Err(Error::InvalidName);
    }
    let (listener, endpoint) = Listener::bind(name).await?;
    Ok(Bound { listener, endpoint })
}

#[cfg(test)]
#[path = "endpoint_tests.rs"]
mod tests;
