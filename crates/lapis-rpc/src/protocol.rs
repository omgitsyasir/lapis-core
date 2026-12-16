//! The messages: what a game may send, what it gets back and what it is told. The shapes are
//! those of `lapis-ipc-types`; this only says which goes with which.

use std::fmt;

use lapis_ipc_types::{
    AchievementSummaryResult, AchievementUnlockedNotice, AchievementUnlockedParams,
    AchievementUnlockedResult, ConflictDetectedNotice, EmptyParams, EmptyResult, ErrorObject,
    HelloResult, INVALID_PARAMS_CODE, INVALID_REQUEST, METHOD_NOT_FOUND, NotificationMethod,
    PARSE_ERROR, PROTOCOL_VERSION, PlatformParams, Response, RichPresenceParams, ScheduledResult,
    SessionInfoResult, StatsUpdatedParams, SyncStateChangedNotice, TakeSnapshotParams,
    UserIdentityParams,
};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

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

/// What a game sends, its params already checked by `lapis-ipc-types`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientMessage {
    Hello {
        token: Token,
        protocol_version: Option<u64>,
    },
    UserIdentity(UserIdentityParams),
    AchievementUnlocked(AchievementUnlockedParams),
    RichPresence(RichPresenceParams),
    SaveFlush(PlatformParams),
    SuspendRequest(PlatformParams),
    StatsUpdated(StatsUpdatedParams),
    SessionInfo,
    AchievementSummary,
    TakeSnapshot(TakeSnapshotParams),
}

/// Who a proven connection speaks for: what `hello` answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admitted {
    pub game_id: Uuid,
    /// The game's own platform, when it is a valid one.
    pub platform: Option<String>,
}

/// The result of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Empty,
    Hello(Admitted),
    Achievement(AchievementUnlockedResult),
    Scheduled,
    SessionInfo(SessionInfoResult),
    AchievementSummary(AchievementSummaryResult),
}

/// Why a request was not carried out: a stable code and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
}

impl Refusal {
    /// The run has ended: the connection is closed after saying so.
    pub const RUN_OVER: Self = Self {
        code: lapis_ipc_types::RUN_OVER,
    };
    /// Answered as JSON-RPC's `-32602`.
    pub const INVALID_PARAMS: Self = Self {
        code: lapis_ipc_types::INVALID_PARAMS,
    };

    pub fn new(code: &'static str) -> Self {
        Self { code }
    }
}

/// What a game is told without asking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notification {
    AchievementUnlocked(AchievementUnlockedNotice),
    Suspended,
    Resumed,
    /// Since IPC 1.2.
    SyncStateChanged(SyncStateChangedNotice),
    /// Since IPC 1.2.
    ConflictDetected(ConflictDetectedNotice),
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
    fn body(self) -> ErrorObject {
        match self {
            Self::Parse => ErrorObject::plain(PARSE_ERROR, "parse error"),
            Self::InvalidRequest => ErrorObject::plain(INVALID_REQUEST, "invalid request"),
            Self::MethodNotFound => ErrorObject::plain(METHOD_NOT_FOUND, "method not found"),
            Self::InvalidParams => ErrorObject::plain(INVALID_PARAMS_CODE, "invalid params"),
            Self::Refused(code) => ErrorObject::refused(code),
        }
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

/// As a JSON value, whose members are written in sorted order.
fn value(message: &impl Serialize) -> Value {
    // Every type here serialises to an object; a failure would be a bug, written as `null`.
    serde_json::to_value(message).unwrap_or(Value::Null)
}

/// A response line, without its newline.
pub(crate) fn response(id: &Value, result: Result<&Reply, ErrorKind>) -> Vec<u8> {
    let response = match result {
        Ok(reply) => Response::result(id.clone(), reply_value(reply)),
        Err(error) => Response::error(id.clone(), error.body()),
    };
    value(&response).to_string().into_bytes()
}

fn reply_value(reply: &Reply) -> Value {
    match reply {
        Reply::Empty => value(&EmptyResult {}),
        Reply::Hello(admitted) => value(&HelloResult {
            protocol_version: PROTOCOL_VERSION,
            game_id: admitted.game_id.to_string(),
            platform: admitted.platform.clone(),
        }),
        Reply::Achievement(result) => value(result),
        Reply::Scheduled => value(&ScheduledResult::default()),
        Reply::SessionInfo(result) => value(result),
        Reply::AchievementSummary(result) => value(result),
    }
}

/// A notification line, without its newline.
pub(crate) fn notification(notification: &Notification) -> Vec<u8> {
    let (method, params) = match notification {
        Notification::AchievementUnlocked(notice) => {
            (NotificationMethod::AchievementUnlocked, value(notice))
        }
        Notification::Suspended => (NotificationMethod::Suspended, value(&EmptyParams {})),
        Notification::Resumed => (NotificationMethod::Resumed, value(&EmptyParams {})),
        Notification::SyncStateChanged(notice) => {
            (NotificationMethod::SyncStateChanged, value(notice))
        }
        Notification::ConflictDetected(notice) => {
            (NotificationMethod::ConflictDetected, value(notice))
        }
    };
    let told = lapis_ipc_types::Notification::new(method.as_str(), params);
    value(&told).to_string().into_bytes()
}
