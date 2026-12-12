//! The engine's persistent log: what goes into it, always redacted, and reading it back.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use chrono::Utc;
use lapis_domain::{
    Diagnostic, DiagnosticFilter, DiagnosticLevel, DiagnosticSource, ExtensionLoadError,
    NewDiagnostic, STORE_IDENTITY_PREFIX, StoreIdentity,
};
use lapis_launch::{ExitSummary, LaunchNotice};
use lapis_saves::HostEnv;
use lapis_store::Store;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::redact::Redactor;
use crate::{EngineEvent, LapisEngine, Result, StartupReport};

/// The most characters of a message.
const MESSAGE_CHARS: usize = 2000;
/// The fewest characters of a name a game gave that are hidden: a shorter one would garble
/// what is said about every game.
const REPORTED_ID_CHARS: usize = 4;

#[derive(Debug)]
pub(crate) struct Log {
    store: Arc<Store>,
    events: broadcast::Sender<EngineEvent>,
    /// Marks the entries of this engine.
    pub run_id: Uuid,
    /// Hides what the host says about the player.
    host: Redactor,
    /// The compat environment of each launched game, hidden in what is said about its runs.
    compat: Mutex<HashMap<Uuid, BTreeSet<String>>>,
}

impl Log {
    pub(crate) fn new(
        store: Arc<Store>,
        events: broadcast::Sender<EngineEvent>,
        env: &HostEnv,
    ) -> Self {
        let mut host = Redactor::default();
        host.hide(&env.home.to_string_lossy(), "~", 2);
        for value in env.values() {
            host.hide(value, "<env>", 8);
        }
        Self {
            store,
            events,
            run_id: Uuid::new_v4(),
            host,
            compat: Mutex::default(),
        }
    }

    pub(crate) fn hide_compat(&self, game_id: Uuid, values: impl IntoIterator<Item = String>) {
        let mut compat = self.compat.lock().unwrap_or_else(PoisonError::into_inner);
        compat.entry(game_id).or_default().extend(values);
    }

    /// Stores and announces each entry. What can't be stored is dropped: a log never fails
    /// what it reports on. Blocking.
    pub(crate) fn write(&self, entries: Vec<NewDiagnostic>) {
        if entries.is_empty() {
            return;
        }
        // Without the accounts nothing can be redacted, so nothing is written.
        let Ok(host) = self.with_accounts() else {
            return;
        };
        for mut entry in entries {
            let mut redactor = host.clone();
            if let (DiagnosticSource::Launch, Some(game)) = (entry.source, entry.game) {
                let compat = self.compat.lock().unwrap_or_else(PoisonError::into_inner);
                for value in compat.get(&game).into_iter().flatten() {
                    redactor.hide(value, "<env>", 4);
                }
            }
            let message = redactor.apply(&entry.message);
            entry.message = message.chars().take(MESSAGE_CHARS).collect();
            if let Ok(diagnostic) = self.store.append_diagnostic(self.run_id, Utc::now(), entry) {
                // Nobody listening is fine.
                let _ = self.events.send(EngineEvent::Diagnostic { diagnostic });
            }
        }
    }

    /// [`write`](Self::write) off the async threads.
    pub(crate) async fn record(self: &Arc<Self>, entries: Vec<NewDiagnostic>) {
        if entries.is_empty() {
            return;
        }
        let log = Arc::clone(self);
        // It can only fail by panicking, and the log is no reason to stop.
        let _ = tokio::task::spawn_blocking(move || log.write(entries)).await;
    }

    fn with_accounts(&self) -> Result<Redactor> {
        let mut redactor = self.host.clone();
        for key in self.store.setting_keys(STORE_IDENTITY_PREFIX)? {
            let Some(identity) = self.store.setting::<StoreIdentity>(&key)? else {
                continue;
            };
            // Only what a game reported has a game in its key.
            let min = if key.contains('@') {
                REPORTED_ID_CHARS
            } else {
                1
            };
            let ids = [
                Some(identity.user_id),
                identity.account_id,
                identity.display_name,
            ];
            for id in ids.iter().flatten() {
                redactor.hide(id, "<id>", min);
            }
        }
        Ok(redactor)
    }
}

impl LapisEngine {
    /// The log entries `filter` picks, newest first, this engine's and earlier ones'.
    pub async fn diagnostics(&self, filter: DiagnosticFilter) -> Result<Vec<Diagnostic>> {
        self.blocking(move |inner| Ok(inner.store.diagnostics(&filter)?))
            .await
    }
}

pub(crate) fn entry(
    level: DiagnosticLevel,
    source: DiagnosticSource,
    code: impl Into<String>,
    message: impl Into<String>,
    game: Option<Uuid>,
) -> NewDiagnostic {
    NewDiagnostic {
        level,
        source,
        code: code.into(),
        message: message.into(),
        game,
    }
}

/// What opening found.
pub(crate) fn startup_entries(report: &StartupReport, store: &Store) -> Vec<NewDiagnostic> {
    use DiagnosticLevel::{Error, Info, Warning};
    let recovery = |level, code: &str, message: String, game| {
        let code = format!("recovery.{code}");
        entry(level, DiagnosticSource::Recovery, code, message, game)
    };
    let mut entries = Vec::new();

    let launches = &report.launches;
    for id in &launches.estimated_sessions {
        let message = format!("session {id} ended unseen; its playtime is estimated");
        entries.push(recovery(Info, "estimatedSession", message, None));
    }
    for id in &launches.abandoned_sessions {
        let message = format!("session {id} ended unseen and was not counted");
        entries.push(recovery(Info, "abandonedSession", message, None));
    }
    let games = [
        (
            &launches.released_games,
            "releasedGame",
            "no longer running",
        ),
        (
            &launches.restored_profiles,
            "restoredProfile",
            "config restored",
        ),
        (&launches.resumed, "resumed", "suspended processes resumed"),
        (
            &launches.stripped_overlays,
            "strippedOverlay",
            "overlay removed",
        ),
        (&launches.still_running, "stillRunning", "still running"),
        (
            &launches.finished_uninstalls,
            "finishedUninstall",
            "uninstalled",
        ),
        (
            &launches.cancelled_uninstalls,
            "cancelledUninstall",
            "not uninstalled",
        ),
    ];
    for (ids, code, message) in games {
        for &id in ids {
            entries.push(recovery(Info, code, message.to_owned(), Some(id)));
        }
    }
    for failed in &launches.failed {
        let message = failed.reason.clone();
        entries.push(recovery(Error, "failed", message, failed.game_id));
    }

    let game_of = |id| {
        store
            .transfer(id)
            .ok()
            .flatten()
            .and_then(|job| job.game_id)
    };
    for &id in &report.transfers.interrupted {
        let message = format!("transfer {id} was interrupted");
        entries.push(recovery(
            Warning,
            "transferInterrupted",
            message,
            game_of(id),
        ));
    }
    for &id in &report.transfers.committed {
        let message = format!("transfer {id} finished installing");
        entries.push(recovery(Info, "transferCommitted", message, game_of(id)));
    }
    for failed in &report.transfers.failed {
        let message = format!("transfer {}: {}", failed.id, failed.reason);
        let game = game_of(failed.id);
        entries.push(recovery(Error, "transferFailed", message, game));
    }

    entries.extend(extension_entries(&report.extension_errors));
    entries
}

pub(crate) fn extension_entries(errors: &[ExtensionLoadError]) -> Vec<NewDiagnostic> {
    let described = errors.iter().map(|error| {
        let name = error.extension_id.as_ref().unwrap_or(&error.folder);
        entry(
            DiagnosticLevel::Warning,
            DiagnosticSource::Extension,
            "extension.loadError",
            format!("{name}: {}", error.message),
            None,
        )
    });
    described.collect()
}

pub(crate) fn notice_entries(game_id: Uuid, notices: &[LaunchNotice]) -> Vec<NewDiagnostic> {
    let described = notices.iter().map(|notice| {
        let (name, message) = describe(notice);
        entry(
            DiagnosticLevel::Warning,
            DiagnosticSource::Launch,
            format!("launch.notice.{name}"),
            message,
            Some(game_id),
        )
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

/// A notice's serialized `type`, and what it means.
fn describe(notice: &LaunchNotice) -> (&'static str, String) {
    let (name, message) = match notice {
        LaunchNotice::ConflictCopy { save_id } => {
            let message = format!("an interrupted restore kept the changes as {save_id}");
            return ("conflictCopy", message);
        }
        LaunchNotice::SkippedConfigSession { game_id, reason } => {
            let message = format!("the config session of {game_id} was skipped: {reason}");
            return ("skippedConfigSession", message);
        }
        LaunchNotice::ScriptFailed { hook, reason } => {
            let message = format!("the {hook} script failed: {reason}");
            return ("scriptFailed", message);
        }
        LaunchNotice::ChangedOutside => ("changedOutside", "the saves changed outside Lapis"),
        LaunchNotice::SkippedLinks => ("skippedLinks", "links among the saves are not backed up"),
        LaunchNotice::SkippedSaveRules => {
            ("skippedSaveRules", "some save paths can't be used here")
        }
        LaunchNotice::OverlayRemoved => ("overlayRemoved", "the overlay of a protected game"),
        LaunchNotice::PrefixNotInitialised => {
            ("prefixNotInitialised", "the prefix doesn't exist yet")
        }
        LaunchNotice::SessionNotRecorded => ("sessionNotRecorded", "playtime may be lost"),
    };
    (name, message.to_owned())
}

#[cfg(test)]
#[path = "diagnostics_tests.rs"]
mod tests;
