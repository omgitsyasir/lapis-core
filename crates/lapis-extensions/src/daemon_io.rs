//! The three tasks that serve one process's pipes: write lines, read and parse lines, and
//! pass stderr on.

use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;

use crate::daemon_channel::{ChannelEnd, LogFn, Shared};
use crate::daemon_wire::parse_daemon;
use crate::lines::{Line, Lines, Overflow};
use crate::wire::MAX_TEXT;

/// The longest stdout line, without its newline.
pub(crate) const MAX_LINE: usize = 8 * 1024 * 1024;

pub(crate) async fn write_loop(
    shared: Arc<Shared>,
    mut stdin: Box<dyn AsyncWrite + Send + Unpin>,
    mut queue: mpsc::Receiver<Vec<u8>>,
) {
    while let Some(line) = queue.recv().await {
        if stdin.write_all(&line).await.is_err() || stdin.flush().await.is_err() {
            shared.close(ChannelEnd::Closed);
            return;
        }
    }
}

pub(crate) async fn read_loop(shared: Arc<Shared>, stdout: Box<dyn AsyncRead + Send + Unpin>) {
    let mut lines = Lines::new(stdout, MAX_LINE, Overflow::Refuse);
    loop {
        let end = match lines.next().await {
            None => ChannelEnd::Closed,
            Some(Line::TooLong) => ChannelEnd::ProtocolBroken("a line is over 8 MiB".into()),
            Some(Line::Text(bytes)) => {
                match parse_daemon(&bytes).and_then(|incoming| shared.incoming(incoming)) {
                    Ok(()) => continue,
                    Err(reason) => ChannelEnd::ProtocolBroken(reason),
                }
            }
        };
        shared.close(end);
        return;
    }
}

pub(crate) async fn log_loop(stderr: Box<dyn AsyncRead + Send + Unpin>, log: LogFn) {
    let mut lines = Lines::new(stderr, MAX_TEXT, Overflow::Truncate);
    while let Some(line) = lines.next().await {
        if let Line::Text(bytes) = line {
            log(String::from_utf8_lossy(&bytes).into_owned());
        }
    }
}

#[cfg(test)]
#[path = "daemon_io_tests.rs"]
mod tests;
