//! The sidecar protocol on the wire: JSON-RPC 2.0, one object per line. See
//! `protocol/v1/lapis-extension-sidecar.md`. Nothing a sidecar sends may panic here.

use std::path::Path;

use lapis_domain::{
    CanonicalId, DeliveredContent, GameVersion, LaunchAction, RomEntry, SavePathRule, TreeHash,
};
use lapis_transfers::{Delivery, ProviderError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt};

use crate::wire_lenient::soften;

pub(crate) const PROTOCOL_VERSION: u32 = 1;
/// The longest stdout line, without its newline.
pub(crate) const MAX_STDOUT_LINE: usize = 1024 * 1024;
/// Longer stderr lines, and longer texts inside messages, are cut to this.
pub(crate) const MAX_TEXT: usize = 8 * 1024;
pub(crate) const CANCEL_LINE: &[u8] = b"{\"jsonrpc\":\"2.0\",\"method\":\"cancel\"}\n";

const REQUEST_ID: u64 = 1;
const DEFAULT_CODE: &str = "sidecar.error";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AcquireParams<'a> {
    pub protocol_version: u32,
    pub capability: &'a str,
    pub job_id: String,
    pub canonical_id: &'a CanonicalId,
    pub title: &'a str,
    pub staging_dir: &'a Path,
    pub data_dir: &'a Path,
    pub driver_state: Option<&'a str>,
    pub attempt: u32,
}

/// The request's line, newline included. Fails on a path that is not UTF-8.
pub(crate) fn acquire_line(params: &AcquireParams<'_>) -> Result<Vec<u8>, serde_json::Error> {
    let params = serde_json::to_value(params)?;
    let request = json!({
        "jsonrpc": "2.0",
        "id": REQUEST_ID,
        "method": "acquire",
        "params": params,
    });
    let mut line = serde_json::to_vec(&request)?;
    line.push(b'\n');
    Ok(line)
}

/// One message from a sidecar.
#[derive(Debug)]
pub(crate) enum Incoming {
    Progress(Progress),
    Log(String),
    DriverState(String),
    /// A notification this version does not know.
    Ignored,
    Response(Result<Delivery, ProviderError>),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Progress {
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub bytes_per_second: Option<f64>,
}

#[derive(Deserialize)]
struct LogParams {
    line: String,
}

#[derive(Deserialize)]
struct StateParams {
    state: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Delivered {
    expected_tree_hash: Option<TreeHash>,
    content: Content,
}

/// [`DeliveredContent`], with every member optional.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct Content {
    actions: Vec<LaunchAction>,
    roms: Vec<RomEntry>,
    save_paths: Vec<SavePathRule>,
    version: Option<GameVersion>,
}

#[derive(Deserialize)]
struct Failure {
    /// Required by JSON-RPC; `data.code` is what the engine goes by.
    #[serde(rename = "code")]
    _code: i64,
    message: String,
    #[serde(default)]
    data: Value,
}

/// Reads one stdout line. The error says how it breaks the protocol.
pub(crate) fn parse(line: &[u8]) -> Result<Incoming, String> {
    let Ok(Value::Object(mut message)) = serde_json::from_slice(line) else {
        return Err("a line is not a JSON object".into());
    };
    if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err("a message is not JSON-RPC 2.0".into());
    }

    if let Some(method) = message.remove("method") {
        if message.contains_key("id") {
            return Err("the sidecar sent a request".into());
        }
        let Value::String(method) = method else {
            return Err("a method is not a string".into());
        };
        let params = message.remove("params").unwrap_or_default();
        return match method.as_str() {
            "progress" => Ok(Incoming::Progress(typed(&method, params)?)),
            "log" => {
                let log: LogParams = typed(&method, params)?;
                Ok(Incoming::Log(clip(log.line)))
            }
            "driverState" => {
                let state: StateParams = typed(&method, params)?;
                Ok(Incoming::DriverState(state.state))
            }
            _ => Ok(Incoming::Ignored),
        };
    }

    if message.get("id").and_then(Value::as_u64) != Some(REQUEST_ID) {
        return Err("a response has the wrong id".into());
    }
    match (message.remove("result"), message.remove("error")) {
        (Some(mut result), None) => {
            soften(&mut result);
            let delivered: Delivered = typed("result", result)?;
            Ok(Incoming::Response(Ok(Delivery {
                expected_tree_hash: delivered.expected_tree_hash,
                content: DeliveredContent {
                    actions: delivered.content.actions,
                    roms: delivered.content.roms,
                    save_paths: delivered.content.save_paths,
                    version: delivered.content.version,
                },
            })))
        }
        (None, Some(error)) => Ok(Incoming::Response(Err(failure(typed("error", error)?)))),
        _ => Err("a response needs either a result or an error".into()),
    }
}

fn typed<T: serde::de::DeserializeOwned>(what: &str, value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| clip(format!("bad '{what}': {e}")))
}

fn failure(error: Failure) -> ProviderError {
    let data = |key: &str| error.data.get(key);
    let code = data("code")
        .and_then(Value::as_str)
        .filter(|code| is_code(code))
        .unwrap_or(DEFAULT_CODE)
        .to_owned();
    let retryable = data("retryable").and_then(Value::as_bool).unwrap_or(false);
    let action = data("action")
        .and_then(Value::as_str)
        .map(|action| clip(action.to_owned()));
    ProviderError {
        code,
        message: clip(error.message),
        retryable,
        action,
    }
}

/// `^[a-z0-9][a-z0-9._-]{0,63}$`
fn is_code(code: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let bytes = code.as_bytes();
    bytes.len() <= 64
        && bytes.first().is_some_and(|b| plain(*b))
        && bytes.iter().all(|b| plain(*b) || b"._-".contains(b))
}

/// Cuts to at most [`MAX_TEXT`] bytes, on a character boundary.
fn clip(mut text: String) -> String {
    if text.len() > MAX_TEXT {
        let mut end = MAX_TEXT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// What to do with a line longer than the limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Overflow {
    Refuse,
    /// Keep its start and drop the rest, up to the next newline.
    Truncate,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Text(Vec<u8>),
    TooLong,
}

/// Splits a pipe into lines without ever holding much more than the limit.
pub(crate) struct Lines<R> {
    reader: R,
    buffer: Vec<u8>,
    max: usize,
    overflow: Overflow,
    discarding: bool,
}

impl<R: AsyncRead + Unpin> Lines<R> {
    pub fn new(reader: R, max: usize, overflow: Overflow) -> Self {
        Self {
            reader,
            buffer: Vec::new(),
            max,
            overflow,
            discarding: false,
        }
    }

    /// The next line without its line ending; `None` once the pipe is closed or broken. An
    /// unterminated last line counts only when truncating. Cancel-safe.
    pub async fn next(&mut self) -> Option<Line> {
        let mut chunk = [0; 4096];
        loop {
            if let Some(end) = self.buffer.iter().position(|b| *b == b'\n') {
                let mut line: Vec<u8> = self.buffer.drain(..=end).collect();
                if std::mem::take(&mut self.discarding) {
                    continue;
                }
                line.pop();
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                if line.len() > self.max {
                    if self.overflow == Overflow::Refuse {
                        return Some(Line::TooLong);
                    }
                    line.truncate(self.max);
                }
                return Some(Line::Text(line));
            }
            if self.discarding {
                self.buffer.clear();
            } else if self.buffer.len() > self.max {
                if self.overflow == Overflow::Refuse {
                    return Some(Line::TooLong);
                }
                self.discarding = true;
                let mut line = std::mem::take(&mut self.buffer);
                line.truncate(self.max);
                return Some(Line::Text(line));
            }
            match self.reader.read(&mut chunk).await {
                Ok(0) | Err(_) => {
                    let rest = std::mem::take(&mut self.buffer);
                    let keep = self.overflow == Overflow::Truncate && !rest.is_empty();
                    return keep.then_some(Line::Text(rest));
                }
                Ok(read) => self.buffer.extend_from_slice(&chunk[..read]),
            }
        }
    }
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
