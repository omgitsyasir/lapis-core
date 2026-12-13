//! The messages: what a game may send, what it gets back and what it is told.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::{Map, Value, json};
use uuid::Uuid;

pub const PROTOCOL_VERSION: u32 = 1;

/// A run's secret. Its `Debug` doesn't show it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Token(String);

impl Token {
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserIdentity {
    pub platform: String,
    pub user_id: String,
    pub account_id: Option<String>,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AchievementReport {
    pub platform: String,
    pub api_name: String,
    /// RFC 3339, not yet checked.
    pub unlocked_at: Option<String>,
    pub current: Option<u32>,
    pub max: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichPresence {
    pub platform: String,
    pub status: Option<String>,
    pub fields: BTreeMap<String, String>,
}

/// What a game sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientMessage {
    Hello {
        token: Token,
        protocol_version: Option<u64>,
    },
    UserIdentity(UserIdentity),
    AchievementUnlocked(AchievementReport),
    RichPresence(RichPresence),
    SaveFlush {
        platform: String,
    },
    SuspendRequest {
        platform: String,
    },
}

/// The result of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Empty,
    Hello {
        game_id: Uuid,
    },
    Achievement {
        first_unlock: bool,
        unlocked_at: Option<String>,
        current: Option<u32>,
        max: Option<u32>,
    },
    Scheduled,
}

/// Why a request was not carried out: a stable code and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
}

impl Refusal {
    /// The run has ended: the connection is closed after saying so.
    pub const RUN_OVER: Self = Self {
        code: "ipc.runOver",
    };
    /// Answered as JSON-RPC's `-32602`.
    pub const INVALID_PARAMS: Self = Self {
        code: "ipc.invalidParams",
    };

    pub fn new(code: &'static str) -> Self {
        Self { code }
    }
}

/// What is stored about an unlocked achievement; each part is sent only when known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AchievementDetails {
    pub name: Option<String>,
    pub description: Option<String>,
    pub rarity: Option<String>,
    /// An absolute path to a local image.
    pub icon_path: Option<String>,
}

/// What a game is told without asking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notification {
    AchievementUnlocked {
        api_name: String,
        unlocked_at: String,
        details: AchievementDetails,
    },
    Suspended,
    Resumed,
}

/// JSON-RPC's own errors and the one for everything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ErrorKind {
    Parse,
    InvalidRequest,
    MethodNotFound,
    InvalidParams,
    Refused(&'static str),
}

impl ErrorKind {
    fn body(self) -> Value {
        let (code, message) = match self {
            Self::Parse => (-32700, "parse error"),
            Self::InvalidRequest => (-32600, "invalid request"),
            Self::MethodNotFound => (-32601, "method not found"),
            Self::InvalidParams => (-32602, "invalid params"),
            Self::Refused(data) => {
                return json!({"code": -32000, "message": data, "data": {"code": data}});
            }
        };
        json!({"code": code, "message": message})
    }
}

impl From<Refusal> for ErrorKind {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::INVALID_PARAMS => Self::InvalidParams,
            Refusal { code } => Self::Refused(code),
        }
    }
}

/// A response line, without its newline.
pub(crate) fn response(id: &Value, result: Result<&Reply, ErrorKind>) -> Vec<u8> {
    let mut object = Map::new();
    object.insert("jsonrpc".into(), "2.0".into());
    object.insert("id".into(), id.clone());
    match result {
        Ok(reply) => object.insert("result".into(), reply_value(reply)),
        Err(error) => object.insert("error".into(), error.body()),
    };
    Value::Object(object).to_string().into_bytes()
}

fn reply_value(reply: &Reply) -> Value {
    match reply {
        Reply::Empty => json!({}),
        Reply::Hello { game_id } => {
            json!({"protocolVersion": PROTOCOL_VERSION, "gameId": game_id.to_string()})
        }
        Reply::Achievement {
            first_unlock,
            unlocked_at,
            current,
            max,
        } => {
            let mut value = json!({"firstUnlock": first_unlock});
            if let Some(at) = unlocked_at {
                value["unlockedAt"] = at.as_str().into();
            }
            if let Some(current) = current {
                value["current"] = (*current).into();
            }
            if let Some(max) = max {
                value["max"] = (*max).into();
            }
            value
        }
        Reply::Scheduled => json!({"scheduled": true}),
    }
}

/// A notification line, without its newline.
pub(crate) fn notification(notification: &Notification) -> Vec<u8> {
    let (method, params) = match notification {
        Notification::AchievementUnlocked {
            api_name,
            unlocked_at,
            details,
        } => (
            "achievementUnlocked",
            unlocked_params(api_name, unlocked_at, details),
        ),
        Notification::Suspended => ("suspended", json!({})),
        Notification::Resumed => ("resumed", json!({})),
    };
    json!({"jsonrpc": "2.0", "method": method, "params": params})
        .to_string()
        .into_bytes()
}

fn unlocked_params(api_name: &str, unlocked_at: &str, details: &AchievementDetails) -> Value {
    let mut params = json!({"apiName": api_name, "unlockedAt": unlocked_at});
    let parts = [
        ("name", &details.name),
        ("description", &details.description),
        ("rarity", &details.rarity),
        ("iconPath", &details.icon_path),
    ];
    for (member, value) in parts {
        if let Some(value) = value {
            params[member] = value.as_str().into();
        }
    }
    params
}
