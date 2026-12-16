//! The framing of a long-lived sidecar (`protocol/v1/lapis-sync.md` §6.3): JSON-RPC 2.0, one
//! object per line. Nothing a sidecar sends may panic here.

use serde_json::{Map, Value, json};

use crate::wire::{MAX_TEXT, UNSUPPORTED, clip, is_code};

/// `{"jsonrpc":"2.0","method":"shutdown"}`: leave within 10 s.
pub(crate) const SHUTDOWN_LINE: &[u8] = b"{\"jsonrpc\":\"2.0\",\"method\":\"shutdown\"}\n";
/// JSON-RPC's "method not found", also what the host answers a sidecar's request with.
pub(crate) const METHOD_NOT_FOUND: i64 = -32601;
const SERVER_ERROR: i64 = -32000;
/// The code of a failure that names none; documented with the `remote.` codes.
const DEFAULT_CODE: &str = "remote.failed";
/// The most `data` of an error that is kept, as JSON.
const MAX_DATA_BYTES: usize = 64 * 1024;

/// One request's line, newline included.
pub(crate) fn request_line(id: u64, method: &str, params: &Value) -> Vec<u8> {
    line(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
}

/// A notification's line: no id, never answered.
pub(crate) fn notification_line(method: &str, params: &Value) -> Vec<u8> {
    line(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
}

/// `$/cancel` for request `id`: give up on it.
pub(crate) fn cancel_line(id: u64) -> Vec<u8> {
    notification_line("$/cancel", &json!({ "id": id }))
}

/// The error response to a request of the sidecar, with the request's own `id`.
pub(crate) fn error_line(id: &Value, rpc_code: i64, message: &str) -> Vec<u8> {
    line(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": rpc_code, "message": message},
    }))
}

/// The answer to a request of the sidecar, with the request's own `id`.
pub(crate) fn result_line(id: &Value, result: &Value) -> Vec<u8> {
    line(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// The failure answer to a request of the sidecar: -32000 with `data.code` = `code` and the
/// members of `data` (when an object) beside it; the shape [`CallFailure`] reads.
pub(crate) fn failure_line(id: &Value, code: &str, message: &str, data: Option<Value>) -> Vec<u8> {
    let mut members = match data {
        Some(Value::Object(members)) => members,
        _ => Map::new(),
    };
    members.insert("code".into(), Value::String(code.to_owned()));
    line(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": SERVER_ERROR, "message": message, "data": members},
    }))
}

fn line(message: &Value) -> Vec<u8> {
    // `Display` of a `Value` can't fail, unlike `to_vec`.
    let mut line = message.to_string().into_bytes();
    line.push(b'\n');
    line
}

/// Why a call failed, as the sidecar said.
#[derive(Debug, Clone, PartialEq)]
pub struct CallFailure {
    /// The JSON-RPC code, `-32000` for the sidecar's own errors.
    pub rpc_code: i64,
    /// Cut to 8 KiB; may be echoed by a careless sidecar, so callers scrub it.
    pub message: String,
    /// `data.code` when it is valid; else `sidecar.unsupported` for `-32601`; else `remote.failed`.
    pub code: String,
    /// `data.retryable`, default false.
    pub retryable: bool,
    /// `data` as sent, `null` when absent or over 64 KiB.
    pub data: Value,
}

impl CallFailure {
    fn read(error: &Value) -> Option<Self> {
        let error = error.as_object()?;
        let rpc_code = error
            .get("code")
            .and_then(Value::as_i64)
            .unwrap_or(SERVER_ERROR);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let mut data = error.get("data").cloned().unwrap_or_default();
        if data.to_string().len() > MAX_DATA_BYTES {
            data = Value::Null;
        }
        let named = data
            .get("code")
            .and_then(Value::as_str)
            .filter(|c| is_code(c));
        let fallback = if rpc_code == METHOD_NOT_FOUND {
            UNSUPPORTED
        } else {
            DEFAULT_CODE
        };
        Some(Self {
            rpc_code,
            message: clip(message.to_owned()),
            code: named.unwrap_or(fallback).to_owned(),
            retryable: data
                .get("retryable")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            data,
        })
    }

    /// `data.paths` as strings: the fields a `remote.invalid-config` failure blames.
    pub fn paths(&self) -> Vec<String> {
        let paths = self.data.get("paths").and_then(Value::as_array);
        let strings = paths.into_iter().flatten().filter_map(Value::as_str);
        strings.map(|path| clip(path.to_owned())).collect()
    }
}

/// One message from a long-lived sidecar.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DaemonIncoming {
    /// The answer to the request with this id.
    Response {
        id: u64,
        outcome: Result<Value, CallFailure>,
    },
    /// Never answered.
    Notification { method: String, params: Value },
    /// A request from the sidecar; absent params are `null`.
    Request {
        id: Value,
        method: String,
        params: Value,
    },
}

/// Reads one stdout line. The error says how it breaks the protocol.
pub(crate) fn parse_daemon(line: &[u8]) -> Result<DaemonIncoming, String> {
    let Ok(Value::Object(mut message)) = serde_json::from_slice(line) else {
        return Err("a line is not a JSON object".into());
    };
    if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err("a message is not JSON-RPC 2.0".into());
    }
    if let Some(method) = message.remove("method") {
        let Value::String(method) = method else {
            return Err("a method is not a string".into());
        };
        let params = message.remove("params").unwrap_or_default();
        if let Some(id) = message.remove("id") {
            return Ok(DaemonIncoming::Request { id, method, params });
        }
        return Ok(DaemonIncoming::Notification { method, params });
    }
    response(message)
}

fn response(mut message: Map<String, Value>) -> Result<DaemonIncoming, String> {
    let Some(id) = message.get("id").and_then(Value::as_u64) else {
        return Err("a response has no usable id".into());
    };
    let outcome = match (message.remove("result"), message.remove("error")) {
        (Some(result), None) => Ok(result),
        (None, Some(error)) => {
            Err(CallFailure::read(&error).ok_or("a response's error is not an object")?)
        }
        _ => return Err("a response needs either a result or an error".into()),
    };
    Ok(DaemonIncoming::Response { id, outcome })
}

/// Longer log lines are cut to this.
pub(crate) const MAX_LOG_LINE: usize = MAX_TEXT;

#[cfg(test)]
#[path = "daemon_wire_tests.rs"]
mod tests;
