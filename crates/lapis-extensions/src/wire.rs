//! The sidecar protocol on the wire: JSON-RPC 2.0, one object per line. See
//! `protocol/v1/lapis-extension-sidecar.md`. Nothing a sidecar sends may panic here.

use std::path::Path;

use lapis_domain::{
    CanonicalId, DeliveredContent, GameVersion, LaunchAction, RomEntry, SavePathRule, TreeHash,
};
use lapis_transfers::{Delivery, ProviderError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::wire_lenient::soften;

pub(crate) const PROTOCOL_VERSION: u32 = 1;
/// The longest stdout line of an `acquire`, without its newline.
pub(crate) const MAX_STDOUT_LINE: usize = 1024 * 1024;
/// Longer stderr lines, and longer texts inside messages, are cut to this.
pub(crate) const MAX_TEXT: usize = 8 * 1024;
pub(crate) const CANCEL_LINE: &[u8] = b"{\"jsonrpc\":\"2.0\",\"method\":\"cancel\"}\n";

pub(crate) const REQUEST_ID: u64 = 1;
const DEFAULT_CODE: &str = "sidecar.error";
/// What a sidecar that does not know a method (JSON-RPC `-32601`) is reported as.
pub(crate) const UNSUPPORTED: &str = "sidecar.unsupported";
const METHOD_NOT_FOUND: i64 = -32601;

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
    /// `"delta"` when the job updates an existing install in place; omitted for a fresh one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<&'a str>,
    /// Read-only folder of the current install, when updating it in place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing_install_dir: Option<&'a Path>,
    /// The build recorded for the game; omitted when unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed_version: Option<WireInstalledVersion<'a>>,
}

/// The installed build as the additive `acquire` field carries it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WireInstalledVersion<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<&'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub depots: Vec<WireDepotVersion<'a>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WireDepotVersion<'a> {
    pub depot_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manifest_id: Option<&'a str>,
}

/// The request's line, newline included. Fails on a path that is not UTF-8.
pub(crate) fn acquire_line(params: &AcquireParams<'_>) -> Result<Vec<u8>, serde_json::Error> {
    request_line("acquire", params)
}

/// One request's line, newline included.
pub(crate) fn request_line(
    method: &str,
    params: &impl Serialize,
) -> Result<Vec<u8>, serde_json::Error> {
    let params = serde_json::to_value(params)?;
    let request = json!({
        "jsonrpc": "2.0",
        "id": REQUEST_ID,
        "method": method,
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
    /// The result as it came; what reads it depends on the method.
    Response(Result<Value, ProviderError>),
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
    /// Required by JSON-RPC; a valid `data.code` is what the engine goes by; without one, `-32601` is unsupported.
    code: i64,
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
        (Some(result), None) => Ok(Incoming::Response(Ok(result))),
        (None, Some(error)) => Ok(Incoming::Response(Err(failure(typed("error", error)?)))),
        _ => Err("a response needs either a result or an error".into()),
    }
}

/// Reads the result of an `acquire`.
pub(crate) fn delivery(mut result: Value) -> Result<Delivery, String> {
    if let Some(content) = result.get_mut("content").and_then(Value::as_object_mut) {
        soften(content, "version");
    }
    let delivered: Delivered = typed("result", result)?;
    Ok(Delivery {
        expected_tree_hash: delivered.expected_tree_hash,
        content: DeliveredContent {
            actions: delivered.content.actions,
            roms: delivered.content.roms,
            save_paths: delivered.content.save_paths,
            version: delivered.content.version,
        },
    })
}

pub(crate) fn typed<T: serde::de::DeserializeOwned>(what: &str, value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| clip(format!("bad '{what}': {e}")))
}

/// A valid `data.code` wins. Without a usable one, `-32601` (method not found) is
/// [`UNSUPPORTED`] and anything else is the default code.
fn failure(error: Failure) -> ProviderError {
    let data = |key: &str| error.data.get(key);
    let code = data("code")
        .and_then(Value::as_str)
        .filter(|code| is_code(code))
        .unwrap_or(if error.code == METHOD_NOT_FOUND {
            UNSUPPORTED
        } else {
            DEFAULT_CODE
        })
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
pub(crate) fn is_code(code: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let bytes = code.as_bytes();
    bytes.len() <= 64
        && bytes.first().is_some_and(|b| plain(*b))
        && bytes.iter().all(|b| plain(*b) || b"._-".contains(b))
}

/// Cuts to at most [`MAX_TEXT`] bytes, on a character boundary.
pub(crate) fn clip(mut text: String) -> String {
    if text.len() > MAX_TEXT {
        let mut end = MAX_TEXT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
