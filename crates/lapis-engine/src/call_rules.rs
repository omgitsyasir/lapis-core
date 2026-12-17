//! What `extension_call` lets a host ask of a process (`protocol/v1/lapis-sync.md` §5.2, §8).
//! Pure: nothing here reads or sends anything.

use std::time::Duration;

use lapis_extensions::DaemonKind;
use serde_json::Value;

/// How long a call may take, the wait for a starting process included.
pub(crate) const CALL_TIME_LIMIT: Duration = Duration::from_secs(60);

/// The longest method name, in bytes.
const MAX_METHOD: usize = 128;

/// The methods of a `Remote` that a host may call, each for one instance.
const REMOTE_OWN: [&str; 5] = ["authorize", "test", "unlock", "lock", "status"];

/// Who a permitted call is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CallTarget {
    Service,
    Remote {
        /// The instance the call names; always set for the methods of [`REMOTE_OWN`].
        remote_id: Option<String>,
    },
}

/// Why a call is refused before anything is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CallRefusal {
    NotAllowed(String),
    MissingRemoteId,
}

fn refuse(why: impl Into<String>) -> CallRefusal {
    CallRefusal::NotAllowed(why.into())
}

/// Whether `method` may be called on a process of `kind` with `params` (`null` counts as `{}`).
pub(crate) fn check_call(
    kind: DaemonKind,
    method: &str,
    params: &Value,
) -> Result<CallTarget, CallRefusal> {
    if method.is_empty() || method.len() > MAX_METHOD {
        return Err(refuse("a method name is 1 to 128 bytes"));
    }
    if method.chars().any(char::is_control) {
        return Err(refuse("a method name has no control characters"));
    }
    if method.starts_with("$/") {
        return Err(refuse("names starting with $/ are the engine's"));
    }
    let object = match params {
        Value::Null => None,
        Value::Object(members) => Some(members),
        _ => return Err(refuse("params must be an object")),
    };
    match kind {
        DaemonKind::Service => match method {
            "initialize" | "shutdown" => Err(refuse(format!("{method} is the engine's"))),
            // The engine is the only sender of what carries friend messages.
            _ if method.starts_with("friend.") => Err(refuse("friend.* is the engine's")),
            _ => Ok(CallTarget::Service),
        },
        DaemonKind::Remote => {
            let remote_id = object.and_then(|members| members.get("remoteId"));
            if REMOTE_OWN.contains(&method) {
                return match remote_id {
                    Some(Value::String(id)) => Ok(CallTarget::Remote {
                        remote_id: Some(id.clone()),
                    }),
                    _ => Err(CallRefusal::MissingRemoteId),
                };
            }
            if method.starts_with("x.") && method.len() > 2 {
                return match remote_id {
                    None => Ok(CallTarget::Remote { remote_id: None }),
                    Some(Value::String(id)) => Ok(CallTarget::Remote {
                        remote_id: Some(id.clone()),
                    }),
                    Some(_) => Err(refuse("remoteId must be a string")),
                };
            }
            Err(refuse(format!("{method} is the engine's")))
        }
    }
}

#[cfg(test)]
#[path = "call_rules_tests.rs"]
mod tests;
