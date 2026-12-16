//! What a `Service` asks of the engine (Since 0.1.0-beta.10): `getGame` and
//! `getPresenceText`, for a service that holds the `library` permission. Params and results
//! are never logged.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_extensions::SidecarRequest;
use serde_json::Value;
use tokio::time::Instant;
use uuid::Uuid;

use crate::EngineError;
use crate::engine::Inner;
use crate::remote_registry::{key, locked};

/// The most requests a second, for each service.
const MAX_PER_SECOND: u32 = 20;
const WINDOW: Duration = Duration::from_secs(1);
const RATE_LIMITED: &str = "extension.rateLimited";

/// How many requests of each service have been admitted in its current second.
#[derive(Debug, Default)]
pub(crate) struct RequestLimits(Mutex<HashMap<String, (Instant, u32)>>);

impl RequestLimits {
    /// Whether one more request of the extension is within its 20 a second.
    pub(crate) fn admit(&self, extension_id: &str, now: Instant) -> bool {
        let mut windows = locked(&self.0);
        let window = windows.entry(key(extension_id)).or_insert((now, 0));
        if now.duration_since(window.0) >= WINDOW {
            *window = (now, 0);
        }
        if window.1 < MAX_PER_SECOND {
            window.1 += 1;
            return true;
        }
        false
    }
}

/// Why a request got no result.
enum Refusal {
    /// -32602, with what was wrong.
    Params(&'static str),
    Engine(EngineError),
}

impl From<EngineError> for Refusal {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

/// Answers `request` of the `Service` `extension`, exactly once.
pub(crate) async fn handle(inner: Arc<Inner>, extension: String, request: SidecarRequest) {
    if !matches!(request.method.as_str(), "getGame" | "getPresenceText") {
        return request.not_found();
    }
    let shared = Arc::clone(&inner);
    let named = extension.clone();
    let library = crate::blocking_count::spawn(move || {
        shared
            .manager
            .daemon_info(&named)
            .is_ok_and(|info| info.library)
    })
    .await
    .unwrap_or(false);
    if !library {
        return request.not_found();
    }
    // Only a service that may ask counts against the limit, so one without `library` is told
    // the method does not exist, however often it asks.
    if !inner
        .services
        .request_limits
        .admit(&extension, Instant::now())
    {
        return request.fail(RATE_LIMITED, "at most 20 requests a second", None);
    }
    match answer(&inner, &extension, &request.method, &request.params).await {
        Ok(result) => request.answer(result),
        Err(Refusal::Params(why)) => request.invalid_params(why),
        Err(Refusal::Engine(error)) => request.fail(error.code, &error.message, error.data),
    }
}

async fn answer(
    inner: &Arc<Inner>,
    extension: &str,
    method: &str,
    params: &Value,
) -> Result<Value, Refusal> {
    let game_id = game_id(params)?;
    let _permit = inner.enter()?;
    if method == "getGame" {
        let (shared, extension) = (Arc::clone(inner), extension.to_owned());
        let game = crate::blocking_count::spawn(move || {
            crate::service_game::get_game(&shared, &extension, game_id)
        })
        .await
        .map_err(EngineError::from)??;
        return Ok(game);
    }
    let language = params
        .get("language")
        .and_then(Value::as_str)
        .ok_or(Refusal::Params("language must be a BCP 47 tag"))?;
    let found = crate::presence_text::lookup(inner, game_id, language).await?;
    Ok(found
        .and_then(|text| serde_json::to_value(text).ok())
        .unwrap_or(Value::Null))
}

fn game_id(params: &Value) -> Result<Uuid, Refusal> {
    let text = params.get("gameId").and_then(Value::as_str);
    text.and_then(|text| Uuid::parse_str(text).ok())
        .ok_or(Refusal::Params("gameId must be the id of a game"))
}

#[cfg(test)]
#[path = "service_requests_tests.rs"]
mod tests;
