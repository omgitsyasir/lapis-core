//! The messages: what a game may send, what it gets back and what it is told. The shapes are
//! those of `lapis-ipc-types`; this only says which goes with which.

use std::collections::BTreeMap;
use std::fmt;

use lapis_ipc_types::{
    AchievementSummaryResult, AchievementUnlockedNotice, AchievementUnlockedParams,
    AchievementUnlockedResult, ConflictDetectedNotice, EmptyParams, EmptyResult, ErrorObject,
    FriendPresenceChangedNotice, FriendRequestReceivedNotice, HelloResult, INVALID_PARAMS_CODE,
    INVALID_REQUEST, METHOD_NOT_FOUND, NotificationMethod, PARSE_ERROR, PROTOCOL_MINOR,
    PROTOCOL_VERSION, PlatformParams, Response, RichPresenceParams, RunAttributesChangedNotice,
    ScheduledResult, SessionInfoResult, SetRunAttributeParams, SetRunAttributeResult,
    StatsUpdatedParams, SyncStateChangedNotice, TakeSnapshotParams, UserIdentityParams,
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
    /// Since IPC 1.3.
    SetRunAttribute(SetRunAttributeParams),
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
    /// The run's attributes as they now are. Since IPC 1.3.
    Attributes(BTreeMap<String, String>),
}

/// Why a request was not carried out: a stable code and, for some, JSON Pointers into the
/// request's params (`data.paths`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
    /// What is at fault, like `/key`; usually empty. Since IPC 1.3.
    pub paths: &'static [&'static str],
}

impl Refusal {
    /// The run has ended: the connection is closed after saying so.
    pub const RUN_OVER: Self = Self {
        code: lapis_ipc_types::RUN_OVER,
        paths: &[],
    };
    /// Answered as JSON-RPC's `-32602`.
    pub const INVALID_PARAMS: Self = Self {
        code: lapis_ipc_types::INVALID_PARAMS,
        paths: &[],
    };

    pub fn new(code: &'static str) -> Self {
        Self { code, paths: &[] }
    }

    /// A refusal that says where in the params the fault is.
    pub fn with_paths(code: &'static str, paths: &'static [&'static str]) -> Self {
        Self { code, paths }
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
    /// Since IPC 1.3.
    RunAttributesChanged(RunAttributesChangedNotice),
    /// Since IPC 1.4.
    FriendPresenceChanged(FriendPresenceChangedNotice),
    /// Since IPC 1.4.
    FriendRequestReceived(FriendRequestReceivedNotice),
}

/// JSON-RPC's own errors and the one for everything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ErrorKind {
    Parse,
    InvalidRequest,
    MethodNotFound,
    InvalidParams,
    Refused(Refusal),
}

impl ErrorKind {
    fn body(self) -> ErrorObject {
        match self {
            Self::Parse => ErrorObject::plain(PARSE_ERROR, "parse error"),
            Self::InvalidRequest => ErrorObject::plain(INVALID_REQUEST, "invalid request"),
            Self::MethodNotFound => ErrorObject::plain(METHOD_NOT_FOUND, "method not found"),
            Self::InvalidParams => ErrorObject::plain(INVALID_PARAMS_CODE, "invalid params"),
            Self::Refused(refusal) => {
                let paths = refusal.paths.iter().map(|path| (*path).to_owned());
                ErrorObject::refused_with_paths(refusal.code, paths.collect())
            }
        }
    }
}

impl From<Refusal> for ErrorKind {
    fn from(refusal: Refusal) -> Self {
        match refusal.code == lapis_ipc_types::INVALID_PARAMS {
            true => Self::InvalidParams,
            false => Self::Refused(refusal),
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
            protocol_minor: Some(PROTOCOL_MINOR),
        }),
        Reply::Achievement(result) => value(result),
        Reply::Scheduled => value(&ScheduledResult::default()),
        Reply::SessionInfo(result) => value(result),
        Reply::AchievementSummary(result) => value(result),
        Reply::Attributes(attributes) => value(&SetRunAttributeResult {
            attributes: attributes.clone(),
        }),
    }
}

/// What makes a notification a repeat of an earlier one to the same connection: a sync notice
/// is one per dataset; nothing else is ever dropped.
pub(crate) fn dedup_key(notification: &Notification) -> Option<String> {
    match notification {
        Notification::SyncStateChanged(notice) => notice.dataset.clone(),
        _ => None,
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
        Notification::RunAttributesChanged(notice) => {
            (NotificationMethod::RunAttributesChanged, value(notice))
        }
        Notification::FriendPresenceChanged(notice) => {
            (NotificationMethod::FriendPresenceChanged, value(notice))
        }
        Notification::FriendRequestReceived(notice) => {
            (NotificationMethod::FriendRequestReceived, value(notice))
        }
    };
    let told = lapis_ipc_types::Notification::new(method.as_str(), params);
    value(&told).to_string().into_bytes()
}
