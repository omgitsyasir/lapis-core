//! The error codes of `extension_call` (`protocol/v1/lapis-sync.md` §5.4, §9) and how a failed
//! call becomes an [`EngineError`]. What a sidecar said reaches the error only scrubbed, and
//! only as `data`.

use std::sync::Arc;

use lapis_extensions::CallError;
use serde_json::json;

use crate::EngineError;
use crate::call_rules::CallRefusal;
use crate::engine::Inner;
use crate::remote_call::MESSAGE_CAP;
use crate::remote_codes::PROTOCOL_MISMATCH;
use crate::remote_scrub::Scrubber;

/// The call is not one a host may make.
pub(crate) const CALL_NOT_ALLOWED: &str = "extension.callNotAllowed";
/// The sidecar answered the call with an error.
pub(crate) const CALL_FAILED: &str = "extension.callFailed";
/// The sidecar did not answer within 60 s.
pub(crate) const CALL_TIMEOUT: &str = "extension.callTimeout";

/// The longest string kept in the `data` a sidecar's error carried.
const DATA_STRING_CAP: usize = 4096;

impl From<CallRefusal> for EngineError {
    fn from(refusal: CallRefusal) -> Self {
        match refusal {
            CallRefusal::NotAllowed(why) => Self::new(CALL_NOT_ALLOWED, why),
            CallRefusal::MissingRemoteId => Self::new(CALL_NOT_ALLOWED, "remoteId is required"),
        }
    }
}

/// What a failed call of `extension` (naming instance `remote_id`, if any) is to the host.
/// `failed` is the code a `Failed` process failed with, when it has one of its own.
pub(crate) async fn call_error(
    inner: &Arc<Inner>,
    extension: &str,
    remote_id: Option<&str>,
    method: &str,
    failed: Option<&'static str>,
    error: CallError,
) -> EngineError {
    match error {
        CallError::NotRunning if failed == Some(PROTOCOL_MISMATCH) => EngineError::new(
            PROTOCOL_MISMATCH,
            format!("extension {extension} speaks another protocol version"),
        ),
        CallError::NotRunning => EngineError::not_running(extension),
        CallError::Timeout => EngineError::new(
            CALL_TIMEOUT,
            format!("extension {extension} did not answer {method} in 60 s"),
        ),
        CallError::Unsupported => failed_with(
            "sidecar.unsupported",
            "the extension does not implement the method",
            serde_json::Value::Null,
            format!("the extension does not implement {method}"),
        ),
        CallError::Failed(failure) => {
            let scrubber = Scrubber::new(inner, extension, remote_id).await;
            let code = scrubber.text(&failure.code, 128);
            let message = scrubber.text(&failure.message, MESSAGE_CAP);
            let data = scrubber.value(failure.data, DATA_STRING_CAP);
            failed_with(
                &code,
                &message,
                data,
                format!("the extension answered {code}"),
            )
        }
    }
}

fn failed_with(code: &str, message: &str, data: serde_json::Value, text: String) -> EngineError {
    let detail = json!({"code": code, "message": message, "data": data});
    EngineError::new(CALL_FAILED, text).with_data(Some(detail))
}
