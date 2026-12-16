//! The notifications of a `Remote` sidecar (`protocol/v1/lapis-sync.md` §6.5).

use lapis_domain::RemoteStatus;
use serde_json::Value;

use crate::daemon_wire::MAX_LOG_LINE;

/// `authorized`: an `authorize` flow ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authorized {
    pub remote_id: String,
    pub ok: bool,
    pub message: Option<String>,
}

/// `progress` of a `putBlob` or `getBlob`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    /// The JSON-RPC id of the request.
    pub request_id: u64,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
}

/// A notification of a sidecar, read.
#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    Authorized(Authorized),
    /// A pull is worth running for this instance.
    RemoteChanged {
        remote_id: String,
    },
    StatusChanged {
        remote_id: String,
        status: RemoteStatus,
    },
    Progress(Progress),
    /// A line for the engine log, cut to 8 KiB.
    Log {
        line: String,
    },
    /// Any other, to forward unchanged.
    Other {
        method: String,
        params: Value,
    },
}

/// Reads notification `method`. A known one with bad params is an error; an unknown one is
/// [`Note::Other`].
pub fn read_note(method: &str, params: &Value) -> Result<Note, String> {
    let text = |name: &str| params.get(name).and_then(Value::as_str);
    let remote = || {
        text("remoteId")
            .map(str::to_owned)
            .ok_or_else(|| format!("'{method}' has no remoteId"))
    };
    match method {
        "authorized" => Ok(Note::Authorized(Authorized {
            remote_id: remote()?,
            ok: params
                .get("ok")
                .and_then(Value::as_bool)
                .ok_or("'authorized' has no ok")?,
            message: text("message").map(|m| crate::wire::clip(m.to_owned())),
        })),
        "remoteChanged" => Ok(Note::RemoteChanged {
            remote_id: remote()?,
        }),
        "statusChanged" => Ok(Note::StatusChanged {
            remote_id: remote()?,
            status: RemoteStatus::from_wire(params)?,
        }),
        "progress" => Ok(Note::Progress(Progress {
            request_id: params
                .get("requestId")
                .and_then(Value::as_u64)
                .ok_or("'progress' has no requestId")?,
            bytes_done: params
                .get("bytesDone")
                .and_then(Value::as_u64)
                .ok_or("'progress' has no bytesDone")?,
            bytes_total: params.get("bytesTotal").and_then(Value::as_u64),
        })),
        "log" => {
            let line = text("line").ok_or("'log' has no line")?;
            Ok(Note::Log { line: cut(line) })
        }
        other => Ok(Note::Other {
            method: other.to_owned(),
            params: params.clone(),
        }),
    }
}

fn cut(line: &str) -> String {
    let mut end = MAX_LOG_LINE.min(line.len());
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    line[..end].to_owned()
}

#[cfg(test)]
#[path = "remote_notes_tests.rs"]
mod tests;
