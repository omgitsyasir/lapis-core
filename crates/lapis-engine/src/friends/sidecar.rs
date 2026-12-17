//! The calls of the friends sidecar (`protocol/v1/lapis-extension-sidecar.md`, "Friends").
//! What is sent and answered is never logged; an error keeps only the sidecar's code.

use std::sync::{Arc, Weak};

use lapis_domain::{TransportId, check_transport_ids, transport_base64_encode};
use lapis_extensions::{BoxFuture, CallError, SidecarDaemon};
use serde_json::{Map, Value, json};

use super::codes::FriendError;
use super::transport::{FriendSend, FriendTransport};
use crate::call_rules::CALL_TIME_LIMIT;
use crate::engine::Inner;

/// The sidecar that carries at the time of each call.
#[derive(Debug)]
pub(super) struct Sidecar {
    inner: Weak<Inner>,
}

/// The process that carries, when one runs.
pub(super) fn daemon(inner: &Inner) -> Option<Arc<SidecarDaemon>> {
    inner.services.daemon(&inner.friends.carrier()?)
}

/// The params of `friend.send`. The scope is always `friend`: nothing goes to own devices.
pub(super) fn send_params(send: &FriendSend) -> Value {
    let mut params = Map::new();
    params.insert("userId".to_owned(), json!(send.user_id));
    params.insert("transportIds".to_owned(), json!(send.transports));
    let message = transport_base64_encode(&send.message);
    params.insert("message".to_owned(), json!(message));
    if let Some(ttl) = send.ttl_seconds {
        params.insert("ttlSeconds".to_owned(), json!(ttl));
    }
    params.insert("scope".to_owned(), json!("friend"));
    Value::Object(params)
}

/// The params of `friend.forgetPeer`.
pub(super) fn forget_params(transport: &TransportId) -> Value {
    json!({ "transport": transport })
}

fn failed(code: &str, retryable: bool) -> FriendError {
    FriendError::TransportFailed {
        code: code.to_owned(),
        retryable,
    }
}

fn error_of(error: CallError) -> FriendError {
    match error {
        CallError::NotRunning => failed("extension.notRunning", true),
        CallError::Timeout => failed("extension.callTimeout", true),
        CallError::Unsupported => failed("sidecar.unsupported", false),
        CallError::Failed(failure) => failed(&failure.code, failure.retryable),
    }
}

fn bad_answer() -> FriendError {
    failed("sidecar.error", false)
}

/// One call to the sidecar. What it said before the answer is taken in first, so that its
/// transport ids are in this device's certificate before anything is built on the answer.
async fn call(inner: Weak<Inner>, method: &str, params: Value) -> Result<Value, FriendError> {
    let (process, inbox) = {
        let inner = inner.upgrade().ok_or(FriendError::NoTransport)?;
        let process = daemon(&inner).ok_or(FriendError::NoTransport)?;
        (process, Arc::clone(&inner.friends.inbox))
    };
    let answer = process
        .call_with_limit(method, params, CALL_TIME_LIMIT)
        .await;
    inbox.settled().await;
    answer.map_err(error_of)
}

impl Sidecar {
    pub(super) fn new(inner: &Arc<Inner>) -> Self {
        Self {
            inner: Arc::downgrade(inner),
        }
    }
}

impl FriendTransport for Sidecar {
    fn pair_start(&self, ttl_seconds: u32) -> BoxFuture<'static, Result<String, FriendError>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            let params = json!({ "ttlSeconds": ttl_seconds });
            let answer = call(inner, "friend.pairStart", params).await?;
            let pairing = answer["pairing"].as_str().filter(|p| !p.is_empty());
            pairing.map(str::to_owned).ok_or_else(bad_answer)
        })
    }

    fn pair_accept(&self, pairing: String) -> BoxFuture<'static, Result<TransportId, FriendError>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            let params = json!({ "pairing": pairing });
            let mut answer = call(inner, "friend.pairAccept", params).await?;
            let transport = serde_json::from_value::<TransportId>(answer["transport"].take());
            let transport = transport.map_err(|_| bad_answer())?;
            check_transport_ids(std::slice::from_ref(&transport)).map_err(|_| bad_answer())?;
            Ok(transport)
        })
    }

    fn forget_peer(&self, transport: TransportId) -> BoxFuture<'static, Result<(), FriendError>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            let params = forget_params(&transport);
            let answer = call(inner, "friend.forgetPeer", params).await?;
            answer["removed"].as_bool().ok_or_else(bad_answer)?;
            Ok(())
        })
    }
}
