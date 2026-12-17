//! Every fixture of `protocol/v1/fixtures/ipc/` replayed through the real server, with a
//! handler that answers each forwarded request as the fixture expects.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lapis_ipc_types::{Method, REFUSED};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::hub::MAX_PER_TOKEN;
use crate::test_support::{Client, name};
use crate::{
    Admitted, ClientMessage, HandlerFuture, Notification, Refusal, Reply, RunHandler, Token, bind,
};

const TOKEN: &str = "fixture-token";
const GAME: &str = "00000000-0000-4000-8000-000000000001";

type Answer = Result<Reply, Refusal>;

#[derive(Debug, Default)]
struct Scripted {
    platform: Option<String>,
    /// The steps marked `"arrival": true`: what a connection is told right after its hello.
    arrival: Vec<Notification>,
    answers: Mutex<HashMap<&'static str, VecDeque<Answer>>>,
}

fn method_of(message: &ClientMessage) -> Method {
    match message {
        ClientMessage::Hello { .. } => Method::Hello,
        ClientMessage::UserIdentity(_) => Method::UserIdentity,
        ClientMessage::AchievementUnlocked(_) => Method::AchievementUnlocked,
        ClientMessage::RichPresence(_) => Method::RichPresence,
        ClientMessage::SaveFlush(_) => Method::SaveFlush,
        ClientMessage::SuspendRequest(_) => Method::SuspendRequest,
        ClientMessage::StatsUpdated(_) => Method::StatsUpdated,
        ClientMessage::SessionInfo => Method::SessionInfo,
        ClientMessage::AchievementSummary => Method::AchievementSummary,
        ClientMessage::TakeSnapshot(_) => Method::TakeSnapshot,
        ClientMessage::SetRunAttribute(_) => Method::SetRunAttribute,
    }
}

impl RunHandler for Scripted {
    fn hello<'a>(&'a self, token: &'a Token) -> HandlerFuture<'a, Option<Admitted>> {
        let admitted = (token.expose() == TOKEN).then(|| Admitted {
            game_id: Uuid::parse_str(GAME).unwrap(),
            platform: self.platform.clone(),
        });
        Box::pin(async move { admitted })
    }

    fn opening(&self, _game_id: Uuid, _token: &Token) -> Vec<Notification> {
        self.arrival.clone()
    }

    fn handle<'a>(
        &'a self,
        _game_id: Uuid,
        _token: &'a Token,
        message: ClientMessage,
    ) -> HandlerFuture<'a, Answer> {
        let method = method_of(&message).as_str();
        let mut answers = self.answers.lock().unwrap();
        let answer = answers.get_mut(method).and_then(VecDeque::pop_front);
        Box::pin(async move { answer.unwrap_or(Ok(Reply::Empty)) })
    }
}

/// What the handler must answer for the fixture to see `expected`; `None` when the server
/// answers by itself.
fn answer(method: Method, expected: &Value) -> Option<Answer> {
    if let Some(error) = expected.get("error") {
        return match error["code"].as_i64() {
            Some(REFUSED) => {
                let code = error["data"]["code"].as_str().unwrap().to_owned();
                let paths: Vec<&'static str> = error["data"]["paths"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|path| &*Box::leak(path.as_str().unwrap().to_owned().into_boxed_str()))
                    .collect();
                let code = Box::leak(code.into_boxed_str());
                let paths = Box::leak(paths.into_boxed_slice());
                Some(Err(Refusal::with_paths(code, paths)))
            }
            Some(-32602) => Some(Err(Refusal::INVALID_PARAMS)),
            _ => None,
        };
    }
    let result = expected["result"].clone();
    Some(Ok(match method {
        Method::AchievementUnlocked => Reply::Achievement(serde_json::from_value(result).unwrap()),
        Method::SaveFlush | Method::TakeSnapshot => Reply::Scheduled,
        Method::SessionInfo => Reply::SessionInfo(serde_json::from_value(result).unwrap()),
        Method::AchievementSummary => {
            Reply::AchievementSummary(serde_json::from_value(result).unwrap())
        }
        Method::SetRunAttribute => {
            Reply::Attributes(serde_json::from_value(result["attributes"].clone()).unwrap())
        }
        _ => Reply::Empty,
    }))
}

fn notification(told: &Value) -> Notification {
    match told["method"].as_str().unwrap() {
        "achievementUnlocked" => Notification::AchievementUnlocked(
            serde_json::from_value(told["params"].clone()).unwrap(),
        ),
        "suspended" => Notification::Suspended,
        "resumed" => Notification::Resumed,
        "syncStateChanged" => {
            Notification::SyncStateChanged(serde_json::from_value(told["params"].clone()).unwrap())
        }
        "conflictDetected" => {
            Notification::ConflictDetected(serde_json::from_value(told["params"].clone()).unwrap())
        }
        "runAttributesChanged" => Notification::RunAttributesChanged(
            serde_json::from_value(told["params"].clone()).unwrap(),
        ),
        "friendPresenceChanged" => Notification::FriendPresenceChanged(
            serde_json::from_value(told["params"].clone()).unwrap(),
        ),
        "friendRequestReceived" => Notification::FriendRequestReceived(
            serde_json::from_value(told["params"].clone()).unwrap(),
        ),
        other => panic!("no notification {other}"),
    }
}

fn fixtures() -> Vec<(String, Value)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../protocol/v1/fixtures/ipc");
    let mut all: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (
                name,
                serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap(),
            )
        })
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

async fn replay(file: &str, fixture: &Value) {
    let steps = fixture["exchange"].as_array().unwrap();
    let hello = steps
        .iter()
        .find_map(|s| s["expect"]["result"].get("gameId").map(|_| s));
    let platform = hello.and_then(|s| s["expect"]["result"]["platform"].as_str());
    let arrival = steps
        .iter()
        .filter(|s| s["arrival"] == true)
        .map(|s| notification(&s["expect"]))
        .collect();
    let handler = Arc::new(Scripted {
        platform: platform.map(str::to_owned),
        arrival,
        ..Scripted::default()
    });
    let bound = bind(&name()).await.unwrap();
    let endpoint = bound.endpoint().to_owned();
    let server = bound.serve(handler.clone());

    // The run's other connections, for a fixture that is one too many.
    let mut others = Vec::new();
    if fixture.to_string().contains("ipc.tooManyConnections") {
        for _ in 0..MAX_PER_TOKEN {
            let mut other = Client::connect(&endpoint).await;
            let line =
                json!({"jsonrpc": "2.0", "id": 0, "method": "hello", "params": {"token": TOKEN}});
            assert!(other.ask(&line.to_string()).await["result"].is_object());
            others.push(other);
        }
    }

    let mut client = Client::connect(&endpoint).await;
    for (n, step) in steps.iter().enumerate() {
        let what = format!("{file} step {n}");
        if let Some(sent) = step.get("send") {
            let method = sent["method"].as_str().and_then(Method::from_name);
            if let (Some(method), Some(id)) = (method, sent.get("id")) {
                let expected = steps[n..].iter().filter_map(|s| s.get("expect"));
                let expected = expected.into_iter().find(|e| e.get("id") == Some(id));
                if let Some(answer) = expected.and_then(|e| answer(method, e)) {
                    let mut answers = handler.answers.lock().unwrap();
                    answers
                        .entry(method.as_str())
                        .or_default()
                        .push_back(answer);
                }
            }
            let line = match sent {
                Value::String(raw) => raw.clone(),
                message => message.to_string(),
            };
            assert!(client.try_send(line.as_bytes()).await, "{what}");
        } else if let Some(expected) = step.get("expect") {
            // An arrival notice comes from `opening`; any other notification is sent now.
            if expected.get("id").is_none() && step["arrival"] != true {
                server.notify(&Token::new(TOKEN), &notification(expected));
            }
            let got = client.receive().await;
            assert_eq!(got.as_ref(), Some(expected), "{what}");
        } else {
            assert_eq!(step["expectClosed"], true, "{what}");
            assert_eq!(client.rest().await, b"", "{what}");
        }
    }
    drop(others);
    server.shutdown().await;
}

#[tokio::test]
async fn every_ipc_fixture_replays_through_the_server() {
    let all = fixtures();
    assert!(all.len() >= 30);
    for (file, fixture) in &all {
        replay(file, fixture).await;
    }
}
