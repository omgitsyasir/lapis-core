//! What the engine does when the process of a `Remote` or `Service` extension changes state,
//! the same for both: the event, the crash-loop diagnostic and the note `extension_processes`
//! reads.

use std::sync::Arc;

use lapis_domain::{DiagnosticLevel, DiagnosticSource};
use lapis_extensions::{DaemonReason, DaemonState};

use crate::EngineEvent;
use crate::diagnostics::entry;
use crate::engine::Inner;
use crate::remote_codes::{CRASH_LOOP, reason_code};
use crate::remote_scrub::Scrubber;

/// The longest process message kept or published.
const MESSAGE: usize = 1024;

/// Publishes `extensionProcessChanged` for `extension` (its id as recorded), notes why for
/// [`crate::extension_processes`], and warns once a process is in a crash loop. Returns the
/// code a `Failed` process failed with, when it has one of its own.
pub(crate) fn state_changed(
    inner: &Arc<Inner>,
    extension: &str,
    state: DaemonState,
    restarts: u32,
    reason: Option<DaemonReason>,
) -> Option<&'static str> {
    let code = reason.as_ref().and_then(reason_code);
    let failed = (state == DaemonState::Failed).then_some(code).flatten();
    let message = reason.as_ref().map(|reason| match code {
        Some(code) => format!("{code}: {reason}"),
        None => reason.to_string(),
    });
    if code == Some(CRASH_LOOP) && state == DaemonState::Failed {
        let text = format!(
            "extension {extension} exited too often and is not started again until it is enabled again"
        );
        let note = entry(
            DiagnosticLevel::Warning,
            DiagnosticSource::Extension,
            CRASH_LOOP,
            text,
            None,
        );
        let log = Arc::clone(&inner.log);
        tokio::spawn(async move { log.record(vec![note]).await });
    }
    // The reason may carry what the sidecar answered: hidden like everything else it says, and
    // published in order with the rest of the extension's output.
    let (shared, id) = (Arc::clone(inner), extension.to_owned());
    let job = Box::pin(async move {
        let message = match message {
            Some(text) => Some(
                Scrubber::for_extension(&shared, &id)
                    .await
                    .text(&text, MESSAGE),
            ),
            None => None,
        };
        shared.services.note_state(&id, message.clone());
        shared.publish(EngineEvent::ExtensionProcessChanged {
            id,
            state,
            restarts,
            message,
        });
    });
    crate::remote_events::enqueue(inner, extension, job);
    failed
}
