//! A sidecar's pipes, split into lines.

use tokio::io::{AsyncRead, AsyncReadExt};

/// What to do with a line longer than the limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Overflow {
    Refuse,
    /// Keep its start and drop the rest, up to the next newline.
    Truncate,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Text(Vec<u8>),
    TooLong,
}

/// Splits a pipe into lines without ever holding much more than the limit.
pub(crate) struct Lines<R> {
    reader: R,
    buffer: Vec<u8>,
    /// How much of `buffer` is known to hold no newline.
    scanned: usize,
    max: usize,
    overflow: Overflow,
    discarding: bool,
}

impl<R: AsyncRead + Unpin> Lines<R> {
    pub fn new(reader: R, max: usize, overflow: Overflow) -> Self {
        Self {
            reader,
            buffer: Vec::new(),
            scanned: 0,
            max,
            overflow,
            discarding: false,
        }
    }

    /// The next line without its line ending; `None` once the pipe is closed or broken. An
    /// unterminated last line counts only when truncating. Cancel-safe.
    pub async fn next(&mut self) -> Option<Line> {
        let mut chunk = [0; 4096];
        loop {
            let newline = self.buffer[self.scanned..].iter().position(|b| *b == b'\n');
            if let Some(found) = newline {
                let end = self.scanned + found;
                self.scanned = 0;
                let mut line: Vec<u8> = self.buffer.drain(..=end).collect();
                if std::mem::take(&mut self.discarding) {
                    continue;
                }
                line.pop();
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                if line.len() > self.max {
                    if self.overflow == Overflow::Refuse {
                        return Some(Line::TooLong);
                    }
                    line.truncate(self.max);
                }
                return Some(Line::Text(line));
            }
            self.scanned = self.buffer.len();
            if self.discarding {
                self.buffer.clear();
                self.scanned = 0;
            } else if self.buffer.len() > self.max {
                if self.overflow == Overflow::Refuse {
                    return Some(Line::TooLong);
                }
                self.discarding = true;
                self.scanned = 0;
                let mut line = std::mem::take(&mut self.buffer);
                line.truncate(self.max);
                return Some(Line::Text(line));
            }
            match self.reader.read(&mut chunk).await {
                Ok(0) | Err(_) => {
                    let rest = std::mem::take(&mut self.buffer);
                    self.scanned = 0;
                    let keep = self.overflow == Overflow::Truncate && !rest.is_empty();
                    return keep.then_some(Line::Text(rest));
                }
                Ok(read) => self.buffer.extend_from_slice(&chunk[..read]),
            }
        }
    }
}
