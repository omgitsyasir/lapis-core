//! The automatic run: after the game is set up or changed, in the background.

use lapis_domain::{DiagnosticLevel, DiagnosticSource};
use lapis_launch::{LaunchError, ProcessorTrigger};
use uuid::Uuid;

use crate::LapisEngine;
use crate::diagnostics::entry;

impl LapisEngine {
    /// Starts the game's processor in the background if it is on and the executable is new
    /// to it; a cheap no-op otherwise. The task holds the engine's guard, like any
    /// operation, so shutdown waits for it. Failures go to the log, never to the caller.
    pub(crate) fn auto_process(&self, id: Uuid) {
        let engine = self.clone();
        tokio::spawn(async move {
            let ran = engine
                .run(move |inner| async move {
                    let launcher = inner.launcher.clone();
                    let result = launcher.run_processor(id, ProcessorTrigger::Auto).await;
                    if let Err(error) = result {
                        note(&inner, id, &error).await;
                    }
                    Ok(())
                })
                .await;
            // Shutting down is no failure worth a log entry.
            drop(ran);
        });
    }
}

/// A game that is running or gone is not worth a log entry: the next change or launch
/// catches up.
async fn note(inner: &crate::engine::Inner, id: Uuid, error: &LaunchError) {
    if matches!(
        error,
        LaunchError::AlreadyRunning(_) | LaunchError::NotInstalled(_) | LaunchError::ShuttingDown
    ) {
        return;
    }
    let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Launch);
    let code = "processor.failed";
    let text = format!("the executable processor could not run: {error}");
    inner
        .log
        .record(vec![entry(level, source, code, text, Some(id))])
        .await;
}
