//! The JSON-RPC 2.0 objects around params and results, and its error codes.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// The `jsonrpc` member of every message.
pub const JSONRPC: &str = "2.0";

/// The line is not JSON; the answer's `id` is `null`.
pub const PARSE_ERROR: i64 = -32700;
/// Not a request object, a batch, or a second `hello`.
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
/// A param is missing, of the wrong type or out of bounds.
pub const INVALID_PARAMS_CODE: i64 = -32602;
/// Everything else; `data.code` says which.
pub const REFUSED: i64 = -32000;

/// A request (with an `id`) or, without one, a notification from the game, which is never
/// answered. An `id` of `null` is kept apart from a missing one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request<P> {
    pub jsonrpc: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<P>,
}

impl<P> Request<P> {
    pub fn new(id: Option<Value>, method: impl Into<String>, params: Option<P>) -> Self {
        Self {
            jsonrpc: JSONRPC.to_owned(),
            id,
            method: method.into(),
            params,
        }
    }
}

/// The answer to a request: `result` or `error`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response<R> {
    pub jsonrpc: String,
    pub id: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<R>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorObject>,
}

impl<R> Response<R> {
    pub fn result(id: Value, result: R) -> Self {
        Self {
            jsonrpc: JSONRPC.to_owned(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn error(id: Value, error: ErrorObject) -> Self {
        Self {
            jsonrpc: JSONRPC.to_owned(),
            id,
            result: None,
            error: Some(error),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorObject {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<ErrorData>,
}

impl ErrorObject {
    /// One of JSON-RPC's own errors, without data.
    pub fn plain(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// A `-32000` whose message and `data.code` are `code`.
    pub fn refused(code: impl Into<String>) -> Self {
        let code = code.into();
        Self {
            code: REFUSED,
            message: code.clone(),
            data: Some(ErrorData {
                code,
                paths: Vec::new(),
            }),
        }
    }

    /// A `-32000` like [`refused`](Self::refused) whose `data.paths` point into the request's
    /// params (RFC 6901), such as `/key`.
    pub fn refused_with_paths(code: impl Into<String>, paths: Vec<String>) -> Self {
        let code = code.into();
        Self {
            code: REFUSED,
            message: code.clone(),
            data: Some(ErrorData { code, paths }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorData {
    /// Stable, like `ipc.rateLimited`.
    pub code: String,
    /// JSON Pointers (RFC 6901) into the request's params of what is at fault; left out when
    /// empty. Since IPC 1.3.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
}

/// A message from the engine that is not answered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notification<P> {
    pub jsonrpc: String,
    pub method: String,
    pub params: P,
}

impl<P> Notification<P> {
    pub fn new(method: impl Into<String>, params: P) -> Self {
        Self {
            jsonrpc: JSONRPC.to_owned(),
            method: method.into(),
            params,
        }
    }
}

/// A member that is there, even as `null`.
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}
