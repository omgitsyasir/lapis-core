//! What a launch noticed, written to the log.

use lapis_domain::{DiagnosticLevel, DiagnosticSource, NewDiagnostic};
use lapis_launch::{ExitSummary, LaunchError, LaunchNotice, ScriptReport};
use uuid::Uuid;

use crate::diagnostics::entry;

pub(crate) fn notice_entries(game_id: Uuid, notices: &[LaunchNotice]) -> Vec<NewDiagnostic> {
    let described = notices.iter().map(|notice| {
        let (level, code, message) = describe(notice);
        let source = DiagnosticSource::Launch;
        entry(level, source, code, message, Some(game_id))
    });
    described.collect()
}

/// What a finished run noticed and what failed after it.
pub(crate) fn exit_entries(game_id: Uuid, summary: &ExitSummary) -> Vec<NewDiagnostic> {
    let mut entries = notice_entries(game_id, &summary.notices);
    entries.extend(summary.errors.iter().map(|error| {
        entry(
            DiagnosticLevel::Error,
            DiagnosticSource::Launch,
            "launch.exitFailed",
            error,
            Some(game_id),
        )
    }));
    entries
}

/// The entry for a script that stopped a launch: its code, hook, exit status and the last
/// of what it wrote to standard error.
pub(crate) fn script_failure(game_id: Uuid, error: &LaunchError) -> Option<NewDiagnostic> {
    let (code, hook, report) = match error {
        LaunchError::ScriptFailed { hook, report, .. } => ("script.failed", hook, report),
        LaunchError::ScriptTimedOut { hook, report, .. } => ("script.timedOut", hook, report),
        _ => return None,
    };
    let message = format!(
        "the {hook} script failed ({}): {}",
        status(report),
        report.stderr_tail
    );
    let source = DiagnosticSource::Launch;
    Some(entry(
        DiagnosticLevel::Error,
        source,
        code,
        message,
        Some(game_id),
    ))
}

fn status(report: &ScriptReport) -> String {
    match (report.timed_out, report.exit_code) {
        (true, _) => "timed out".to_owned(),
        (false, Some(code)) => format!("exit {code}"),
        (false, None) => "ended by a signal".to_owned(),
    }
}

/// A notice's level, log code and meaning.
fn describe(notice: &LaunchNotice) -> (DiagnosticLevel, String, String) {
    use DiagnosticLevel::{Info, Warning};
    let warn = |name: &str, message: String| (Warning, format!("launch.notice.{name}"), message);
    match notice {
        LaunchNotice::ConflictCopy { save_id } => {
            let message = format!("an interrupted restore kept the changes as {save_id}");
            warn("conflictCopy", message)
        }
        LaunchNotice::SkippedConfigSession { game_id, reason } => {
            let message = format!("the config session of {game_id} was skipped: {reason}");
            warn("skippedConfigSession", message)
        }
        LaunchNotice::ScriptFailed {
            hook,
            scope,
            code,
            exit_code,
            timed_out,
            stderr_tail,
            ..
        } => {
            let how = match (timed_out, exit_code) {
                (true, _) => "timed out".to_owned(),
                (false, Some(code)) => format!("exit {code}"),
                (false, None) => "ended by a signal".to_owned(),
            };
            let message = format!("the {hook} {scope} script failed ({how}): {stderr_tail}");
            (Warning, code.clone(), message)
        }
        LaunchNotice::ScriptsSkipped => (
            Info,
            "script.skipped".to_owned(),
            "scripts skipped: disabled".to_owned(),
        ),
        LaunchNotice::ChangedOutside => warn(
            "changedOutside",
            "the saves changed outside Lapis".to_owned(),
        ),
        LaunchNotice::SkippedLinks => warn(
            "skippedLinks",
            "links among the saves are not backed up".to_owned(),
        ),
        LaunchNotice::SkippedSaveRules => warn(
            "skippedSaveRules",
            "some save paths can't be used here".to_owned(),
        ),
        LaunchNotice::OverlayRemoved => warn(
            "overlayRemoved",
            "the overlay of a protected game".to_owned(),
        ),
        LaunchNotice::PrefixNotInitialised => warn(
            "prefixNotInitialised",
            "the prefix doesn't exist yet".to_owned(),
        ),
        LaunchNotice::ProcessorSkipped { code, reason } => (
            Warning,
            code.clone(),
            format!("the game ran with its original executable: {reason}"),
        ),
        LaunchNotice::OverlayPrepareSkipped {
            extension_id,
            code,
            reason,
        } => {
            let message =
                format!("the prepare of overlay '{extension_id}' was skipped ({code}): {reason}");
            warn("overlayPrepareSkipped", message)
        }
        LaunchNotice::SessionNotRecorded => {
            warn("sessionNotRecorded", "playtime may be lost".to_owned())
        }
    }
}
