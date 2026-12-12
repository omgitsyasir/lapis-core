//! Reading lines of bounded length.

use std::io;

use tokio::io::{AsyncBufRead, AsyncBufReadExt};

/// The most bytes a line may have, without its newline.
pub(crate) const MAX_LINE: usize = 64 * 1024;

/// The next line into `line`, without its newline; `false` at a clean end. A line over
/// [`MAX_LINE`] and an end inside a line are errors, and at no point is more than that held.
pub(crate) async fn read_line(
    reader: &mut (impl AsyncBufRead + Unpin),
    line: &mut Vec<u8>,
) -> io::Result<bool> {
    line.clear();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return if line.is_empty() {
                Ok(false)
            } else {
                Err(io::ErrorKind::UnexpectedEof.into())
            };
        }
        let newline = available.iter().position(|&b| b == b'\n');
        let take = newline.unwrap_or(available.len());
        if take > MAX_LINE.saturating_sub(line.len()) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
        }
        line.extend(available.iter().take(take));
        let used = take + usize::from(newline.is_some());
        reader.consume(used);
        if newline.is_some() {
            return Ok(true);
        }
    }
}

#[cfg(test)]
#[path = "frame_tests.rs"]
mod tests;
