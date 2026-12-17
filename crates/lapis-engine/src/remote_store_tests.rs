//! What the fake remote holds and how it answers each method of §6.4.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

/// How a `getBlob` writes its file.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) enum GetBlob {
    #[default]
    Normal,
    /// This many bytes, whatever the blob is.
    Oversize(usize),
    /// A directory where the file should be.
    Directory,
}

/// Runs once, inside the first `pushOps` that arrives (a restart during a pass, for one).
#[derive(Clone)]
pub(crate) struct PushHook(pub Arc<dyn Fn() + Send + Sync>);

impl std::fmt::Debug for PushHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PushHook")
    }
}

/// What the remote holds, and the switches of a test.
#[derive(Debug)]
pub(crate) struct Remote0 {
    pub ops: Vec<Value>,
    op_ids: HashSet<String>,
    batches: HashSet<String>,
    pub blobs: HashMap<String, Vec<u8>>,
    pub status: HashMap<String, Value>,
    /// `configure` answers `remote.invalid-config` with these paths.
    pub invalid: Option<Vec<String>>,
    /// Scripted answers by method, taken one at a time.
    pub errors: HashMap<String, VecDeque<Value>>,
    pub requests: Vec<(String, Value)>,
    /// Notifications of the host, by method.
    pub notes: Vec<(String, Value)>,
    pub get_blob: GetBlob,
    /// `initialize` answers this protocol version.
    pub protocol: u64,
    /// A request of this method makes the process exit.
    pub crash_on: Option<String>,
    pub page: usize,
    /// What `status` answers for an instance that has no status of its own.
    pub default_status: Value,
    pub on_push: Option<PushHook>,
}

impl Default for Remote0 {
    fn default() -> Self {
        Self {
            ops: Vec::new(),
            op_ids: HashSet::new(),
            batches: HashSet::new(),
            blobs: HashMap::new(),
            status: HashMap::new(),
            invalid: None,
            errors: HashMap::new(),
            requests: Vec::new(),
            notes: Vec::new(),
            get_blob: GetBlob::Normal,
            protocol: 1,
            crash_on: None,
            page: usize::MAX,
            default_status: json!({"state": "ok"}),
            on_push: None,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct FakeRemoteStore(pub Mutex<Remote0>);

impl FakeRemoteStore {
    pub(crate) fn state(&self) -> std::sync::MutexGuard<'_, Remote0> {
        self.0.lock().unwrap()
    }

    /// Makes the next `method` fail with `code`.
    pub(crate) fn fail(&self, method: &str, code: &str, message: &str) {
        let error = json!({"code": -32000, "message": message, "data": {"code": code}});
        self.state()
            .errors
            .entry(method.into())
            .or_default()
            .push_back(error);
    }

    pub(crate) fn requests_of(&self, method: &str) -> Vec<Value> {
        let all = &self.state().requests;
        all.iter()
            .filter(|(m, _)| m == method)
            .map(|(_, p)| p.clone())
            .collect()
    }

    pub(crate) fn notes_of(&self, method: &str) -> Vec<Value> {
        let all = &self.state().notes;
        all.iter()
            .filter(|(m, _)| m == method)
            .map(|(_, p)| p.clone())
            .collect()
    }

    pub(crate) fn methods(&self) -> Vec<String> {
        self.state()
            .requests
            .iter()
            .map(|(m, _)| m.clone())
            .collect()
    }
}

pub(crate) fn answer(
    state: &mut Remote0,
    configured: &mut HashSet<String>,
    method: &str,
    p: &Value,
) -> Result<Value, Value> {
    let fail = |code: &str, data: Value| {
        let mut data = data;
        data["code"] = json!(code);
        Err(json!({"code": -32000, "message": format!("{code} happened"), "data": data}))
    };
    state.requests.push((method.to_owned(), p.clone()));
    if let Some(error) = state.errors.get_mut(method).and_then(VecDeque::pop_front) {
        return Err(error);
    }
    let id = p["remoteId"].as_str().unwrap_or_default().to_owned();
    match method {
        "initialize" => return Ok(json!({"protocolVersion": state.protocol})),
        "configure" => {
            if let Some(paths) = state.invalid.clone() {
                return fail("remote.invalid-config", json!({"paths": paths}));
            }
            configured.insert(id);
            return Ok(json!({}));
        }
        // Not an instance's: the engine does not look at them.
        _ if method.starts_with("x.") => return Ok(json!({"echo": p})),
        _ if !configured.contains(&id) => return fail("remote.unknown-instance", json!({})),
        _ => {}
    }
    match method {
        "status" => Ok(state
            .status
            .get(&id)
            .cloned()
            .unwrap_or(state.default_status.clone())),
        "forget" => {
            configured.remove(&id);
            Ok(json!({}))
        }
        "authorize" => Ok(json!({"authUrl": "https://example.invalid/auth"})),
        "test" | "lock" => Ok(json!({})),
        "unlock" => {
            state.status.insert(id, json!({"state": "ok"}));
            Ok(json!({}))
        }
        "pullOps" => {
            let from = p["cursor"]
                .as_str()
                .and_then(|c| c.parse().ok())
                .unwrap_or(0usize);
            let size = (p["limit"].as_u64().unwrap_or(100) as usize).min(state.page);
            let to = state.ops.len().min(from + size);
            let ops = state.ops.get(from..to).unwrap_or_default().to_vec();
            Ok(json!({"ops": ops, "cursor": to.to_string(), "more": to < state.ops.len()}))
        }
        "pushOps" => {
            if let Some(hook) = state.on_push.take() {
                (hook.0)();
            }
            let batch = p["batchId"].as_str().unwrap_or_default().to_owned();
            let ops = p["ops"].as_array().cloned().unwrap_or_default();
            if state.batches.insert(batch) {
                for op in &ops {
                    if state
                        .op_ids
                        .insert(op["opId"].as_str().unwrap_or_default().to_owned())
                    {
                        state.ops.push(op.clone());
                    }
                }
            }
            Ok(json!({"accepted": ops.len()}))
        }
        "hasBlobs" => {
            let asked = p["hashes"].as_array().cloned().unwrap_or_default();
            let held = asked
                .into_iter()
                .filter(|h| state.blobs.contains_key(h.as_str().unwrap_or_default()));
            Ok(json!({"present": held.collect::<Vec<_>>()}))
        }
        "putBlob" => match fs::read(p["path"].as_str().unwrap_or_default()) {
            Ok(bytes) => {
                state
                    .blobs
                    .insert(p["hash"].as_str().unwrap_or_default().to_owned(), bytes);
                Ok(json!({}))
            }
            Err(_) => fail("remote.failed", json!({})),
        },
        "getBlob" => {
            let hash = p["hash"].as_str().unwrap_or_default();
            let path = p["path"].as_str().unwrap_or_default();
            let Some(bytes) = state.blobs.get(hash).cloned() else {
                return fail("remote.blob-unavailable", json!({"retryable": true}));
            };
            match state.get_blob {
                GetBlob::Normal => fs::write(path, &bytes).map(|()| bytes.len()),
                GetBlob::Oversize(n) => fs::write(path, vec![0u8; n]).map(|()| n),
                GetBlob::Directory => fs::create_dir(path).map(|()| 1),
            }
            .map_or_else(
                |_| fail("remote.failed", json!({})),
                |n| Ok(json!({"sizeBytes": n})),
            )
        }
        _ => Err(json!({"code": -32601, "message": "method not found"})),
    }
}
