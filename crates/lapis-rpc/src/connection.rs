//! One connection: the handshake, then one message at a time, with a writer beside it.

use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use lapis_ipc_types::{ATTRIBUTE_REQUESTS_PER_SECOND, RATE_LIMITED, TOO_MANY_CONNECTIONS};
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout};
use uuid::Uuid;

use crate::endpoint::{Stream, flusher};
use crate::frame::read_line;
use crate::hub::{Closed, Hub, Queue};
use crate::limit::Bucket;
use crate::parse::{Incoming, parse};
use crate::protocol::{ErrorKind, dedup_key, notification, response};
use crate::{ClientMessage, Refusal, Reply, RunHandler, Token};

/// How long a new connection has to say hello.
pub(crate) const HELLO_DEADLINE: Duration = Duration::from_secs(5);
/// `setRunAttribute` requests one connection may make at once, on top of the run's allowance.
const ATTRIBUTE_BURST: u32 = ATTRIBUTE_REQUESTS_PER_SECOND;
/// How long a last answer has to be read before the connection goes.
const LINGER: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq, Eq)]
enum End {
    /// Nothing is said, or nothing more can be.
    Now,
    /// The last answer is queued and should arrive.
    AfterWriting,
}

pub(crate) async fn run(
    stream: Stream,
    id: u64,
    hub: Arc<Hub>,
    handler: Arc<dyn RunHandler>,
    (queue, lines): (Queue, mpsc::Receiver<Vec<u8>>),
    closed: Closed,
) {
    let flush = flusher(&stream);
    let (read, write) = tokio::io::split(stream);
    let mut reader = BufReader::new(read);
    let mut writer = pin!(write_lines(write, lines));
    let end = tokio::select! {
        biased;
        // The hub let go (a run is over): what it queued before still goes out.
        _ = closed => End::AfterWriting,
        end = converse(&mut reader, id, &hub, handler.as_ref(), &queue) => end,
        () = &mut writer => End::Now,
    };
    // Frees the hub's sender, so that the writer ends once it has written what is left.
    hub.remove(id);
    drop(queue);
    if end == End::AfterWriting {
        let _ = timeout(LINGER, async {
            writer.await;
            // On Windows, closing a pipe drops what the client has not read yet.
            flush.flush().await;
            drain(&mut reader).await;
        })
        .await;
    }
}

async fn write_lines(mut write: impl AsyncWrite + Unpin, mut lines: mpsc::Receiver<Vec<u8>>) {
    while let Some(mut line) = lines.recv().await {
        line.push(b'\n');
        if write.write_all(&line).await.is_err() || write.flush().await.is_err() {
            return;
        }
    }
    let _ = write.shutdown().await;
}

/// Reads and drops until the other end closes: closing over unread input could lose the
/// last answer.
async fn drain(reader: &mut (impl AsyncBufRead + Unpin)) {
    while let Ok(available) = reader.fill_buf().await {
        let read = available.len();
        if read == 0 {
            return;
        }
        reader.consume(read);
    }
}

async fn converse(
    reader: &mut (impl AsyncBufRead + Unpin),
    id: u64,
    hub: &Hub,
    handler: &dyn RunHandler,
    queue: &Queue,
) -> End {
    let mut line = Vec::new();
    let Some((token, hello_id)) = hello(reader, &mut line).await else {
        return End::Now;
    };
    let Some(admitted) = handler.hello(&token).await else {
        return End::Now;
    };
    let game_id = admitted.game_id;
    let first = || {
        let hello = hello_id
            .as_ref()
            .map(|id| response(id, Ok(&Reply::Hello(admitted))));
        hello.into_iter().collect()
    };
    if !hub.prove(id, game_id, &token, first) {
        let refused = Err(ErrorKind::Refused(Refusal::new(TOO_MANY_CONNECTIONS)));
        return match answer(queue, hello_id.as_ref(), refused).await {
            true => End::AfterWriting,
            false => End::Now,
        };
    }
    // Bound, so subscribed: what the run is sent from now on is held until the snapshot is sent.
    let snapshot = handler.opening(game_id, &token);
    let snapshot = snapshot
        .iter()
        .map(|told| (notification(told), dedup_key(told)));
    hub.open(id, snapshot.collect());
    let rate = (ATTRIBUTE_BURST, ATTRIBUTE_REQUESTS_PER_SECOND);
    let mut attributes = Bucket::with_rate(Instant::now(), rate.0, rate.1);
    loop {
        if !matches!(read_line(reader, &mut line).await, Ok(true)) {
            return End::Now;
        }
        let Incoming { id, message } = parse(&line);
        // A `setRunAttribute` counts against the run's allowance and then the connection's.
        let attribute = matches!(message, Ok(ClientMessage::SetRunAttribute(_)));
        let allowed = hub.allow(&token) && (!attribute || attributes.take(Instant::now()));
        if !allowed {
            let limited = Err(ErrorKind::Refused(Refusal::new(RATE_LIMITED)));
            if !answer(queue, id.as_ref(), limited).await {
                return End::Now;
            }
            continue;
        }
        let result = handle(handler, game_id, &token, message).await;
        let over = result == Err(ErrorKind::from(Refusal::RUN_OVER));
        let result = result.as_ref().map_err(|&error| error);
        if !answer(queue, id.as_ref(), result).await {
            return End::Now;
        }
        if over {
            return End::AfterWriting;
        }
    }
}

/// The token and request id of a first line that is a hello in time.
async fn hello(
    reader: &mut (impl AsyncBufRead + Unpin),
    line: &mut Vec<u8>,
) -> Option<(Token, Option<Value>)> {
    let read = timeout(HELLO_DEADLINE, read_line(reader, line)).await;
    if !matches!(read, Ok(Ok(true))) {
        return None;
    }
    let Incoming { id, message } = parse(line);
    match message {
        Ok(ClientMessage::Hello { token, .. }) => Some((token, id)),
        _ => None,
    }
}

async fn handle(
    handler: &dyn RunHandler,
    game_id: Uuid,
    token: &Token,
    message: Result<ClientMessage, ErrorKind>,
) -> Result<Reply, ErrorKind> {
    match message? {
        ClientMessage::Hello { .. } => Err(ErrorKind::InvalidRequest),
        message => Ok(handler.handle(game_id, token, message).await?),
    }
}

/// Waits for room in the queue, which stalls only this connection's reading. A message
/// without an id is not answered. False once nothing can be written.
async fn answer(queue: &Queue, id: Option<&Value>, result: Result<&Reply, ErrorKind>) -> bool {
    match id {
        Some(id) => queue.send(response(id, result)).await.is_ok(),
        None => true,
    }
}
