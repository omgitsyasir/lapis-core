//! The methods the engine sends a `Remote` sidecar and what it answers
//! (`protocol/v1/lapis-sync.md` §6.4). Builders write the `params`, readers check a `result`;
//! nothing a sidecar answers may panic here.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::time::Duration;

use lapis_domain::{REMOTE_PROTOCOL, RemoteStatus};
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// The most hashes one `hasBlobs` asks about.
pub const MAX_HAS_BLOBS: usize = 1000;
/// The longest cursor, in bytes.
const MAX_CURSOR: usize = 64 * 1024;
/// Member names of a sidecar call that host params never replace.
pub const RESERVED_PARAMS: [&str; 4] = ["remoteId", "config", "secrets", "protocolVersion"];

/// How long a call may take before it is cancelled (§6.4 table); 60 s for any other method.
pub fn time_limit(method: &str) -> Duration {
    let seconds = match method {
        "initialize" | "forget" | "lock" => 10,
        "status" => 30,
        "pushOps" | "pullOps" => 120,
        "putBlob" | "getBlob" => 30 * 60,
        _ => 60,
    };
    Duration::from_secs(seconds)
}

/// `initialize` of a `Remote`: who the host is and which instances exist. `host` is
/// `hostParams`.
pub fn initialize_params(
    device_id: &str,
    engine_version: &str,
    remote_ids: &[String],
    host: &Map<String, Value>,
) -> Value {
    initialize_params_for("Remote", device_id, engine_version, Some(remote_ids), host)
}

/// `initialize` of a daemon of `kind` (`Remote` or `Service`). `remote_ids` is left out of
/// the params when `None`, as it is for a `Service`.
pub fn initialize_params_for(
    kind: &str,
    device_id: &str,
    engine_version: &str,
    remote_ids: Option<&[String]>,
    host: &Map<String, Value>,
) -> Value {
    let mut params = json!({
        "protocolVersion": REMOTE_PROTOCOL,
        "kind": kind,
        "deviceId": device_id,
        "engineVersion": engine_version,
        "hostParams": host,
    });
    if let (Some(ids), Some(members)) = (remote_ids, params.as_object_mut()) {
        members.insert("remoteIds".into(), json!(ids));
    }
    params
}

/// The `protocolVersion` an `initialize` answered with.
pub fn initialize_result(result: &Value) -> Result<u32, String> {
    result
        .get("protocolVersion")
        .and_then(Value::as_u64)
        .and_then(|version| u32::try_from(version).ok())
        .ok_or_else(|| "initialize answered without a protocolVersion".to_owned())
}

/// `configure`: an instance's config (secrets removed) and its secrets by pointer. Never shows
/// the secrets or the host params in `Debug`.
#[derive(Clone)]
pub struct ConfigureParams {
    pub remote_id: String,
    pub config: Value,
    pub secrets: BTreeMap<String, String>,
    pub host: Map<String, Value>,
}

impl ConfigureParams {
    /// The params: the host params are members of it too, but never replace one of
    /// [`RESERVED_PARAMS`].
    pub fn to_value(&self) -> Value {
        let mut params = Map::new();
        params.insert("remoteId".into(), json!(self.remote_id));
        params.insert("config".into(), self.config.clone());
        params.insert("secrets".into(), json!(self.secrets));
        merge_host(&mut params, &self.host);
        Value::Object(params)
    }
}

impl fmt::Debug for ConfigureParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConfigureParams")
            .field("remote_id", &self.remote_id)
            .field("config", &self.config)
            .field(
                "secrets",
                &format_args!("<{} redacted>", self.secrets.len()),
            )
            .field("host", &"<redacted>")
            .finish()
    }
}

/// The notification that tells a running sidecar its host params changed.
pub const HOST_PARAMS_CHANGED: &str = "hostParamsChanged";

/// The params of [`HOST_PARAMS_CHANGED`]: the new host params, whole.
pub fn host_params_changed_params(host: &Map<String, Value>) -> Value {
    json!({ "hostParams": host })
}

/// `authorize`, with the host params as members.
pub fn authorize_params(remote_id: &str, host: &Map<String, Value>) -> Value {
    let mut params = Map::new();
    params.insert("remoteId".into(), json!(remote_id));
    merge_host(&mut params, host);
    Value::Object(params)
}

fn merge_host(params: &mut Map<String, Value>, host: &Map<String, Value>) {
    for (name, value) in host {
        if !RESERVED_PARAMS.contains(&name.as_str()) {
            params.entry(name.clone()).or_insert_with(|| value.clone());
        }
    }
}

/// The params of `forget`, `test`, `lock` and `status`.
pub fn remote_params(remote_id: &str) -> Value {
    json!({ "remoteId": remote_id })
}

/// The URL `authorize` answered with.
pub fn authorize_result(result: &Value) -> Result<String, String> {
    match result.get("authUrl").and_then(Value::as_str) {
        Some(url) if !url.is_empty() => Ok(url.to_owned()),
        _ => Err("authorize answered without an authUrl".to_owned()),
    }
}

/// What `test` answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestOutcome {
    pub ok: bool,
    pub message: Option<String>,
}

pub fn test_result(result: &Value) -> Result<TestOutcome, String> {
    let Some(ok) = result.get("ok").and_then(Value::as_bool) else {
        return Err("test answered without ok".to_owned());
    };
    let message = result.get("message").and_then(Value::as_str);
    Ok(TestOutcome {
        ok,
        message: message.map(|m| crate::wire::clip(m.to_owned())),
    })
}

/// `unlock`: the passphrase is never shown in `Debug`.
#[derive(Clone)]
pub struct UnlockParams {
    pub remote_id: String,
    pub passphrase: String,
    pub create: bool,
}

impl UnlockParams {
    pub fn to_value(&self) -> Value {
        json!({"remoteId": self.remote_id, "passphrase": self.passphrase, "create": self.create})
    }
}

impl fmt::Debug for UnlockParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnlockParams")
            .field("remote_id", &self.remote_id)
            .field("passphrase", &"<redacted>")
            .field("create", &self.create)
            .finish()
    }
}

/// What `status` answered.
pub fn status_result(result: &Value) -> Result<RemoteStatus, String> {
    RemoteStatus::from_wire(result)
}

/// `pushOps`: `batch_id` is sent as a lowercase hyphenated UUID.
pub fn push_ops_params(remote_id: &str, batch_id: Uuid, ops: &[Value]) -> Value {
    json!({"remoteId": remote_id, "batchId": batch_id.hyphenated().to_string(), "ops": ops})
}

pub fn push_ops_result(result: &Value) -> Result<u32, String> {
    result
        .get("accepted")
        .and_then(Value::as_u64)
        .and_then(|accepted| u32::try_from(accepted).ok())
        .ok_or_else(|| "pushOps answered without accepted".to_owned())
}

/// `pullOps` from `cursor` (`None` for the beginning), at most `limit` ops.
pub fn pull_ops_params(remote_id: &str, cursor: Option<&str>, limit: u32) -> Value {
    json!({"remoteId": remote_id, "cursor": cursor, "limit": limit})
}

/// A page of ops.
#[derive(Debug, Clone, PartialEq)]
pub struct PulledOps {
    pub ops: Vec<Value>,
    /// Opaque: printable ASCII, 1 byte to 64 KiB.
    pub cursor: String,
    pub more: bool,
}

pub fn pull_ops_result(result: &Value) -> Result<PulledOps, String> {
    let ops = result
        .get("ops")
        .and_then(Value::as_array)
        .ok_or("pullOps answered without ops")?;
    let cursor = result
        .get("cursor")
        .and_then(Value::as_str)
        .ok_or("pullOps answered without a cursor")?;
    if cursor.is_empty()
        || cursor.len() > MAX_CURSOR
        || !cursor.bytes().all(|b| (0x20..=0x7e).contains(&b))
    {
        return Err("pullOps answered with an invalid cursor".to_owned());
    }
    let more = result
        .get("more")
        .and_then(Value::as_bool)
        .ok_or("pullOps answered without more")?;
    Ok(PulledOps {
        ops: ops.clone(),
        cursor: cursor.to_owned(),
        more,
    })
}

/// `hasBlobs`; fails for more than [`MAX_HAS_BLOBS`] hashes.
pub fn has_blobs_params(remote_id: &str, hashes: &[String]) -> Result<Value, String> {
    if hashes.len() > MAX_HAS_BLOBS {
        return Err(format!(
            "hasBlobs asks about at most {MAX_HAS_BLOBS} hashes"
        ));
    }
    Ok(json!({"remoteId": remote_id, "hashes": hashes}))
}

/// The hashes among `asked` that `hasBlobs` says are present; any other it names is dropped.
pub fn has_blobs_result(result: &Value, asked: &[String]) -> Result<BTreeSet<String>, String> {
    let present = result
        .get("present")
        .and_then(Value::as_array)
        .ok_or("hasBlobs answered without present")?;
    let asked: BTreeSet<&str> = asked.iter().map(String::as_str).collect();
    let named = present.iter().filter_map(Value::as_str);
    Ok(named
        .filter(|hash| asked.contains(hash))
        .map(str::to_owned)
        .collect())
}

/// `putBlob`: `path` is the file in `up/`; fails when it is not UTF-8.
pub fn put_blob_params(
    remote_id: &str,
    hash: &str,
    size_bytes: u64,
    path: &Path,
) -> Result<Value, String> {
    let path = path.to_str().ok_or("the blob path is not UTF-8")?;
    Ok(json!({"remoteId": remote_id, "hash": hash, "sizeBytes": size_bytes, "path": path}))
}

/// `getBlob`: `path` does not exist yet; fails when it is not UTF-8.
pub fn get_blob_params(remote_id: &str, hash: &str, path: &Path) -> Result<Value, String> {
    let path = path.to_str().ok_or("the blob path is not UTF-8")?;
    Ok(json!({"remoteId": remote_id, "hash": hash, "path": path}))
}

/// The size `getBlob` wrote.
pub fn get_blob_result(result: &Value) -> Result<u64, String> {
    result
        .get("sizeBytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| "getBlob answered without sizeBytes".to_owned())
}

#[cfg(test)]
#[path = "remote_wire_tests.rs"]
mod tests;
