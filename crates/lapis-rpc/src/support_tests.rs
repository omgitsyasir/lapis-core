//! A scripted handler and a client over the real pipe or socket.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};
use tokio::time::timeout;
use uuid::Uuid;

use crate::{
    Admitted, ClientMessage, HandlerFuture, IpcServer, Refusal, Reply, RunHandler, Token, bind,
};

/// The longest a test waits for anything.
pub(crate) const PATIENCE: Duration = Duration::from_secs(20);

#[cfg(windows)]
pub(crate) type Stream = tokio::net::windows::named_pipe::NamedPipeClient;
#[cfg(unix)]
pub(crate) type Stream = tokio::net::UnixStream;

#[cfg(windows)]
pub(crate) async fn open(endpoint: &str) -> Stream {
    use tokio::net::windows::named_pipe::ClientOptions;
    let waiting = async {
        loop {
            match ClientOptions::new().open(endpoint) {
                Ok(stream) => break stream,
                // Every instance is taken for a moment.
                Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        }
    };
    timeout(PATIENCE, waiting).await.expect("no pipe")
}

#[cfg(unix)]
pub(crate) async fn open(endpoint: &str) -> Stream {
    Stream::connect(endpoint).await.unwrap()
}

/// Token `"token-N"` is the game of `N`. A message for platform `over` ends the run, one for
/// `refuse` is refused.
#[derive(Debug, Default)]
pub(crate) struct Fake {
    pub seen: Mutex<Vec<(Uuid, ClientMessage)>>,
}

pub(crate) fn game(n: u32) -> Uuid {
    Uuid::from_u128(u128::from(n) + 1)
}

pub(crate) fn token(n: u32) -> Token {
    Token::new(format!("token-{n}"))
}

impl RunHandler for Fake {
    fn hello<'a>(&'a self, token: &'a Token) -> HandlerFuture<'a, Option<Admitted>> {
        let n = token.expose().strip_prefix("token-");
        let found = n.and_then(|n| n.parse().ok()).map(|n| Admitted {
            game_id: game(n),
            platform: None,
        });
        Box::pin(async move { found })
    }

    fn handle<'a>(
        &'a self,
        game_id: Uuid,
        _token: &'a Token,
        message: ClientMessage,
    ) -> HandlerFuture<'a, Result<Reply, Refusal>> {
        Box::pin(async move {
            let platform = match &message {
                ClientMessage::SaveFlush(params) | ClientMessage::SuspendRequest(params) => {
                    params.platform.clone()
                }
                // A key named like a platform ends the run, or is refused, the same way.
                ClientMessage::SetRunAttribute(params) => params.key.clone(),
                _ => String::new(),
            };
            self.seen.lock().unwrap().push((game_id, message));
            match platform.as_str() {
                "over" => Err(Refusal::RUN_OVER),
                "refuse" => Err(Refusal::new("test.refused")),
                _ => Ok(Reply::Empty),
            }
        })
    }
}

/// A served endpoint and its name, for binding it again.
pub(crate) async fn server_named(name: &str) -> (IpcServer, Arc<Fake>, String) {
    let bound = bind(name).await.unwrap();
    let endpoint = bound.endpoint().to_owned();
    let handler = Arc::new(Fake::default());
    (bound.serve(handler.clone()), handler, endpoint)
}

pub(crate) fn name() -> String {
    Uuid::new_v4().simple().to_string()
}

pub(crate) async fn server() -> (IpcServer, Arc<Fake>, String) {
    server_named(&name()).await
}

pub(crate) fn request(id: u64, method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

pub(crate) struct Client {
    pub reader: BufReader<ReadHalf<Stream>>,
    pub writer: WriteHalf<Stream>,
}

impl Client {
    pub(crate) async fn connect(endpoint: &str) -> Self {
        let (reader, writer) = tokio::io::split(open(endpoint).await);
        Self {
            reader: BufReader::new(reader),
            writer,
        }
    }

    /// Connected and through the handshake as run `n`.
    pub(crate) async fn hello(endpoint: &str, n: u32) -> Self {
        let mut client = Self::connect(endpoint).await;
        let answer = client.ask(&Self::hello_line(n)).await;
        assert_eq!(answer["result"]["gameId"], game(n).to_string(), "{answer}");
        client
    }

    pub(crate) fn hello_line(n: u32) -> String {
        request(0, "hello", json!({"token": token(n).expose()}))
    }

    /// Whether it went out; the other end may have closed.
    pub(crate) async fn try_send(&mut self, line: &[u8]) -> bool {
        let line = [line, b"\n"].concat();
        let sent = timeout(PATIENCE, self.writer.write_all(&line)).await;
        sent.expect("the write stalled").is_ok()
    }

    pub(crate) async fn send(&mut self, line: &str) {
        assert!(self.try_send(line.as_bytes()).await, "closed");
    }

    /// The next line; `None` once the connection is closed.
    pub(crate) async fn receive(&mut self) -> Option<Value> {
        let mut line = String::new();
        let read = timeout(PATIENCE, self.reader.read_line(&mut line)).await;
        match read.expect("nothing came") {
            Ok(read) if read > 0 => Some(serde_json::from_str(&line).unwrap()),
            _ => None,
        }
    }

    pub(crate) async fn ask(&mut self, line: &str) -> Value {
        self.send(line).await;
        self.receive().await.expect("closed")
    }

    /// Every byte still to come, once the connection is closed.
    pub(crate) async fn rest(&mut self) -> Vec<u8> {
        let mut all = Vec::new();
        // An error is a close too: a reset socket or a disconnected pipe.
        let read = timeout(PATIENCE, self.reader.read_to_end(&mut all)).await;
        let _ = read.expect("not closed");
        all
    }
}
