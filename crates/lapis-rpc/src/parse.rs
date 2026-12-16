//! One line into a typed message. Nothing here indexes or slices what a game sent.

use lapis_ipc_types::{EmptyParams, HelloParams, Method, Validate};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::protocol::ErrorKind;
use crate::{ClientMessage, Token};

/// A request, or a notification when `id` is `None`.
#[derive(Debug)]
pub(crate) struct Incoming {
    pub id: Option<Value>,
    pub message: Result<ClientMessage, ErrorKind>,
}

impl Incoming {
    /// An error that is answered even without an id, because no id could be read.
    fn unreadable(error: ErrorKind) -> Self {
        Self {
            id: Some(Value::Null),
            message: Err(error),
        }
    }
}

/// `line` is without its newline; a trailing `\r` is accepted.
pub(crate) fn parse(line: &[u8]) -> Incoming {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let value: Value = match serde_json::from_slice(line) {
        Ok(value) => value,
        Err(_) => return Incoming::unreadable(ErrorKind::Parse),
    };
    // A batch is not supported.
    let Value::Object(mut object) = value else {
        return Incoming::unreadable(ErrorKind::InvalidRequest);
    };
    let id = match object.remove("id") {
        None => None,
        Some(id @ (Value::String(_) | Value::Number(_) | Value::Null)) => Some(id),
        Some(_) => return Incoming::unreadable(ErrorKind::InvalidRequest),
    };
    let versioned = object.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
    let method = object.get("method").and_then(Value::as_str);
    let Some(method) = method.filter(|_| versioned).map(str::to_owned) else {
        return Incoming {
            id: Some(id.unwrap_or(Value::Null)),
            message: Err(ErrorKind::InvalidRequest),
        };
    };
    let message = message(&method, object.remove("params"));
    Incoming { id, message }
}

fn message(method: &str, params: Option<Value>) -> Result<ClientMessage, ErrorKind> {
    let method = Method::from_name(method).ok_or(ErrorKind::MethodNotFound)?;
    let params = match params {
        None => Value::Object(Map::new()),
        Some(params @ Value::Object(_)) => params,
        Some(_) => return Err(ErrorKind::InvalidParams),
    };
    Ok(match method {
        Method::Hello => {
            let hello: HelloParams = checked(params)?;
            ClientMessage::Hello {
                token: Token::new(hello.token),
                protocol_version: hello.protocol_version,
            }
        }
        Method::UserIdentity => ClientMessage::UserIdentity(checked(params)?),
        Method::AchievementUnlocked => ClientMessage::AchievementUnlocked(checked(params)?),
        Method::RichPresence => ClientMessage::RichPresence(checked(params)?),
        Method::SaveFlush => ClientMessage::SaveFlush(checked(params)?),
        Method::SuspendRequest => ClientMessage::SuspendRequest(checked(params)?),
        Method::StatsUpdated => ClientMessage::StatsUpdated(checked(params)?),
        Method::SessionInfo => {
            checked::<EmptyParams>(params)?;
            ClientMessage::SessionInfo
        }
        Method::AchievementSummary => {
            checked::<EmptyParams>(params)?;
            ClientMessage::AchievementSummary
        }
        Method::TakeSnapshot => ClientMessage::TakeSnapshot(checked(params)?),
        Method::SetRunAttribute => ClientMessage::SetRunAttribute(checked(params)?),
    })
}

/// The params read into their type and checked. A member that is `null` counts as absent;
/// unknown ones are ignored.
fn checked<T: DeserializeOwned + Validate>(params: Value) -> Result<T, ErrorKind> {
    let mut params: T = serde_json::from_value(params).map_err(|_| ErrorKind::InvalidParams)?;
    params.validate().map_err(|_| ErrorKind::InvalidParams)?;
    Ok(params)
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
