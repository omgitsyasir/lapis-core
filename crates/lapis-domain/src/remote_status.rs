//! What a `Remote` sidecar reports about an instance (`protocol/v1/lapis-sync.md` §6.4).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::RemoteEncryption;

/// The longest `message`, in bytes.
const MAX_MESSAGE_BYTES: usize = 8 * 1024;
/// The largest `detail`, as JSON.
const MAX_DETAIL_BYTES: usize = 16 * 1024;

/// How an instance is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteState {
    Ok,
    /// A pass runs, but part of the remote is down.
    Degraded,
    /// Unreachable right now.
    Offline,
    AuthRequired,
    Locked,
    Error,
}

/// What the person should do about a status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteAction {
    Authorize,
    EditConfig,
    Unlock,
    Create,
}

impl RemoteAction {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "authorize" => Some(Self::Authorize),
            "editConfig" => Some(Self::EditConfig),
            "unlock" => Some(Self::Unlock),
            "create" => Some(Self::Create),
            _ => None,
        }
    }
}

/// `{state, code?, action?, message?, usedBytes?, quotaBytes?, detail?, encryption?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub state: RemoteState,
    /// A stable code, `^[a-z0-9][a-z0-9._-]{0,63}$`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<RemoteAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_bytes: Option<u64>,
    /// Opaque to core; an object of at most 16 KiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
    /// What an instance of a `perInstance` remote says of itself once it has verified its
    /// format: `none` or `endToEnd`. Core reads it for no other remote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encryption: Option<RemoteEncryption>,
}

impl RemoteStatus {
    /// A status of state `error`.
    pub fn error(code: &str, message: &str) -> Self {
        Self {
            state: RemoteState::Error,
            code: Some(code.to_owned()),
            action: None,
            message: Some(cut(message, MAX_MESSAGE_BYTES)),
            used_bytes: None,
            quota_bytes: None,
            detail: None,
            encryption: None,
        }
    }

    /// Reads what a sidecar sent. Unknown fields are ignored; a code of the wrong shape, an
    /// unknown action or `encryption`, a bad number and a `detail` that is not a small object
    /// are dropped; a message is cut to 8 KiB. An unknown or missing state is an error.
    pub fn from_wire(wire: &Value) -> Result<Self, String> {
        let Some(map) = wire.as_object() else {
            return Err("a status must be an object".into());
        };
        let state = match map.get("state").and_then(Value::as_str) {
            Some(text) => serde_json::from_value(Value::String(text.to_owned()))
                .map_err(|_| format!("unknown state '{}'", cut(text, 64)))?,
            None => return Err("a status needs a state".into()),
        };
        let text = |name: &str| map.get(name).and_then(Value::as_str);
        Ok(Self {
            state,
            code: text("code").filter(|code| is_code(code)).map(str::to_owned),
            action: text("action").and_then(RemoteAction::parse),
            message: text("message").map(|message| cut(message, MAX_MESSAGE_BYTES)),
            used_bytes: map.get("usedBytes").and_then(Value::as_u64),
            quota_bytes: map.get("quotaBytes").and_then(Value::as_u64),
            detail: detail(map),
            encryption: text("encryption").and_then(encryption),
        })
    }
}

/// The two values an instance may report.
fn encryption(text: &str) -> Option<RemoteEncryption> {
    match text {
        "none" => Some(RemoteEncryption::None),
        "endToEnd" => Some(RemoteEncryption::EndToEnd),
        _ => None,
    }
}

fn detail(map: &Map<String, Value>) -> Option<Value> {
    let detail = map.get("detail").filter(|value| value.is_object())?;
    let size = serde_json::to_vec(detail).ok()?.len();
    (size <= MAX_DETAIL_BYTES).then(|| detail.clone())
}

/// Whether `code` matches `^[a-z0-9][a-z0-9._-]{0,63}$`.
pub(crate) fn is_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    (1..=64).contains(&bytes.len())
        && matches!(bytes[0], b'a'..=b'z' | b'0'..=b'9')
        && bytes
            .iter()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
}

/// `text` cut to at most `max` bytes on a character boundary.
fn cut(text: &str, max: usize) -> String {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

#[cfg(test)]
#[path = "remote_status_tests.rs"]
mod tests;
