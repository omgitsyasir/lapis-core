//! The named pipe. Only this user and SYSTEM can open it, and no remote client gets in.

use std::fs::File;
use std::io;
use std::mem;
use std::os::windows::io::AsHandle;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::windows::named_pipe::{NamedPipeServer, PipeMode, ServerOptions};

use crate::{Error, Result};

/// A closed pipe is freed a moment later, so the first bind is tried this often.
const BIND_TRIES: u32 = 10;
const RETRY: Duration = Duration::from_millis(50);

#[derive(Debug)]
pub(crate) struct Listener {
    path: String,
    /// The instance the next client gets. There always is one, which keeps the name ours.
    next: NamedPipeServer,
}

/// The server end of one connection, disconnected when dropped.
#[derive(Debug)]
pub(crate) struct Stream(NamedPipeServer);

fn create(path: &str, first: bool) -> io::Result<NamedPipeServer> {
    let mut options = ServerOptions::new();
    options
        .first_pipe_instance(first)
        .reject_remote_clients(true)
        .pipe_mode(PipeMode::Byte);
    lapis_proc::create_user_pipe(&options, path)
}

impl Listener {
    pub(crate) async fn bind(name: &str) -> Result<(Self, String)> {
        let path = format!(r"\\.\pipe\lapis-{name}");
        let mut tries = 1;
        let next = loop {
            match create(&path, true) {
                Ok(next) => break next,
                Err(_) if tries < BIND_TRIES => tokio::time::sleep(RETRY).await,
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    return Err(Error::InUse);
                }
                Err(error) => return Err(error.into()),
            }
            tries += 1;
        };
        let listener = Self {
            path: path.clone(),
            next,
        };
        Ok((listener, path))
    }

    /// May be cancelled without losing a client.
    pub(crate) async fn accept(&mut self) -> io::Result<Stream> {
        let connected = self.next.connect().await;
        // The next instance comes first, so the name is never without one.
        match connected.and_then(|()| create(&self.path, false)) {
            Ok(next) => Ok(Stream(mem::replace(&mut self.next, next))),
            Err(error) => {
                let _ = self.next.disconnect();
                tokio::time::sleep(RETRY).await;
                Err(error)
            }
        }
    }
}

/// Waits until the client has read what was written to its pipe.
///
/// `DisconnectNamedPipe` (what dropping the [`Stream`] does) discards what the client has not
/// read, so a connection that ends flushes first. It is a duplicate of the pipe's handle:
/// `File::sync_all` is `FlushFileBuffers`, with no `unsafe` here.
pub(crate) struct Flusher(Option<File>);

pub(crate) fn flusher(stream: &Stream) -> Flusher {
    let handle = stream.0.as_handle().try_clone_to_owned();
    Flusher(handle.ok().map(File::from))
}

impl Flusher {
    /// Blocks a thread of the runtime's blocking pool until the client has read everything or
    /// the pipe is disconnected, which the caller does when its time is up.
    pub(crate) async fn flush(self) {
        if let Some(file) = self.0 {
            let _ = tokio::task::spawn_blocking(move || file.sync_all()).await;
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // The last resort: also ends a write the client never read, which would keep the
        // instance alive, and a flush still waiting on the client.
        let _ = self.0.disconnect();
    }
}

impl AsyncRead for Stream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buf)
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}
