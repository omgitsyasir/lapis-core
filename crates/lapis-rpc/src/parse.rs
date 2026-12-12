//! One line into a typed message. Nothing here indexes or slices what a game sent.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::protocol::ErrorKind;
use crate::{AchievementReport, ClientMessage, RichPresence, Token, UserIdentity};

const MAX_PLATFORM: usize = 32;
const MAX_STATUS: usize = 256;
const MAX_FIELDS: usize = 20;
const MAX_FIELD_KEY: usize = 64;
const MAX_FIELD_VALUE: usize = 256;
const MAX_DISPLAY_NAME: usize = 256;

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
    let known = [
        "hello",
        "userIdentity",
        "achievementUnlocked",
        "richPresence",
        "saveFlush",
        "suspendRequest",
    ];
    if !known.contains(&method) {
        return Err(ErrorKind::MethodNotFound);
    }
    let params = match params {
        None => Map::new(),
        Some(Value::Object(params)) => params,
        Some(_) => return Err(ErrorKind::InvalidParams),
    };
    let params = Params(params);
    Ok(match method {
        "hello" => ClientMessage::Hello {
            token: Token::new(params.required("token")?),
            protocol_version: params.number("protocolVersion")?,
        },
        "userIdentity" => ClientMessage::UserIdentity(UserIdentity {
            platform: params.platform()?,
            user_id: params.required("userId")?,
            account_id: params.string("accountId")?,
            display_name: params.bounded("displayName", MAX_DISPLAY_NAME)?,
        }),
        "achievementUnlocked" => ClientMessage::AchievementUnlocked(AchievementReport {
            platform: params.platform()?,
            api_name: params.required("apiName")?,
            unlocked_at: params.string("unlockedAt")?,
            current: params.count("current")?,
            max: params.count("max")?,
        }),
        "richPresence" => ClientMessage::RichPresence(RichPresence {
            platform: params.platform()?,
            status: params.bounded("status", MAX_STATUS)?,
            fields: params.fields()?,
        }),
        "saveFlush" => ClientMessage::SaveFlush {
            platform: params.platform()?,
        },
        _ => ClientMessage::SuspendRequest {
            platform: params.platform()?,
        },
    })
}

/// The params object. A member that is `null` counts as absent; unknown ones are ignored.
struct Params(Map<String, Value>);

impl Params {
    fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name).filter(|value| !value.is_null())
    }

    fn string(&self, name: &str) -> Result<Option<String>, ErrorKind> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(ErrorKind::InvalidParams),
        }
    }

    fn required(&self, name: &str) -> Result<String, ErrorKind> {
        self.string(name)?.ok_or(ErrorKind::InvalidParams)
    }

    fn bounded(&self, name: &str, max: usize) -> Result<Option<String>, ErrorKind> {
        let text = self.string(name)?;
        if text.as_ref().is_some_and(|t| t.len() > max) {
            return Err(ErrorKind::InvalidParams);
        }
        Ok(text)
    }

    fn number(&self, name: &str) -> Result<Option<u64>, ErrorKind> {
        match self.get(name) {
            None => Ok(None),
            Some(value) => value.as_u64().map(Some).ok_or(ErrorKind::InvalidParams),
        }
    }

    fn count(&self, name: &str) -> Result<Option<u32>, ErrorKind> {
        let number = self.number(name)?;
        number
            .map(u32::try_from)
            .transpose()
            .map_err(|_| ErrorKind::InvalidParams)
    }

    fn platform(&self) -> Result<String, ErrorKind> {
        let name = self.required("platform")?.to_ascii_lowercase();
        let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        if (1..=MAX_PLATFORM).contains(&name.len()) && name.bytes().all(allowed) {
            Ok(name)
        } else {
            Err(ErrorKind::InvalidParams)
        }
    }

    fn fields(&self) -> Result<BTreeMap<String, String>, ErrorKind> {
        let fields = match self.get("fields") {
            None => return Ok(BTreeMap::new()),
            Some(Value::Object(fields)) if fields.len() <= MAX_FIELDS => fields,
            Some(_) => return Err(ErrorKind::InvalidParams),
        };
        fields
            .iter()
            .map(|(key, value)| match value.as_str() {
                Some(value) if key.len() <= MAX_FIELD_KEY && value.len() <= MAX_FIELD_VALUE => {
                    Ok((key.clone(), value.to_owned()))
                }
                _ => Err(ErrorKind::InvalidParams),
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
