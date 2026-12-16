//! The `savePathHints` and `configPathHints` of a description: rules a metadata provider
//! suggests, stored on the game and never applied. Each hint is checked on its own; a bad
//! one is dropped and reported, never refusing the description.

use lapis_domain::{
    ConfigPathRule, DiagnosticLevel, DiagnosticSource, GameEntity, RuleSuggestion, SavePathRule,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

use crate::config_rules::check_config_paths;
use crate::diagnostics::entry;
use crate::editing::check_new_save_paths;
use crate::engine::Inner;

/// The most hints of one kind.
const MAX_HINTS: usize = 32;
/// The longest reason, in bytes.
const MAX_REASON_BYTES: usize = 256;
const DROPPED: &str = "metadata.hintsDropped";

/// The hints that passed, their reasons naming the capability. `None` leaves what is stored.
#[derive(Debug, Default)]
pub(crate) struct Hints {
    pub save_paths: Option<Vec<RuleSuggestion<SavePathRule>>>,
    pub config_paths: Option<Vec<RuleSuggestion<ConfigPathRule>>>,
    pub dropped: usize,
    pub capability: String,
}

/// Checks both lists; each dropped hint goes into `skipped`.
pub(crate) fn check_hints(
    capability: &str,
    save_paths: Option<Vec<Value>>,
    config_paths: Option<Vec<Value>>,
    skipped: &mut Vec<String>,
) -> Hints {
    let mut hints = Hints {
        capability: capability.to_owned(),
        ..Hints::default()
    };
    hints.save_paths = save_paths.map(|items| {
        let fits = |r: &SavePathRule| {
            !fixed(&r.path)
                && !r.working_dir.as_deref().is_some_and(fixed)
                && check_new_save_paths(std::slice::from_ref(r)).is_ok()
        };
        let same = |a: &SavePathRule, b: &SavePathRule| a.path == b.path && a.include == b.include;
        let kept = keep("savePathHints", items, fits, same, capability, skipped);
        hints.dropped += kept.1;
        kept.0
    });
    hints.config_paths = config_paths.map(|items| {
        let fits = |r: &ConfigPathRule| {
            !fixed(&r.path) && check_config_paths(std::slice::from_ref(r)).is_ok()
        };
        let same = |a: &ConfigPathRule, b: &ConfigPathRule| a.path == b.path;
        let kept = keep("configPathHints", items, fits, same, capability, skipped);
        hints.dropped += kept.1;
        kept.0
    });
    hints
}

/// A path that names a place of its own instead of a portable one.
fn fixed(path: &str) -> bool {
    path.starts_with(['/', '\\'])
        || path.contains(':')
        || path.split(['/', '\\']).any(|s| s == "..")
}

/// The hints of one member that pass, and how many were dropped.
fn keep<R: DeserializeOwned>(
    member: &str,
    items: Vec<Value>,
    fits: impl Fn(&R) -> bool,
    same: impl Fn(&R, &R) -> bool,
    capability: &str,
    skipped: &mut Vec<String>,
) -> (Vec<RuleSuggestion<R>>, usize) {
    let mut kept: Vec<RuleSuggestion<R>> = Vec::new();
    let mut dropped = 0;
    for (index, item) in items.into_iter().enumerate() {
        let path = item.pointer("/rule/path").and_then(Value::as_str);
        let label = path.map_or_else(|| index.to_string(), str::to_owned);
        let parsed = serde_json::from_value::<RuleSuggestion<R>>(item).ok();
        let usable = parsed.filter(|hint| {
            let reason = hint.reason.trim();
            !reason.is_empty()
                && hint.reason.len() <= MAX_REASON_BYTES
                && fits(&hint.rule)
                && !kept.iter().any(|k| same(&k.rule, &hint.rule))
                && kept.len() < MAX_HINTS
        });
        match usable {
            Some(hint) => kept.push(RuleSuggestion::new(
                hint.rule,
                format!("{capability}: {}", hint.reason.trim()),
            )),
            None => {
                dropped += 1;
                skipped.push(format!("{member}:{label}"));
            }
        }
    }
    (kept, dropped)
}

impl Hints {
    /// Replaces the stored hints of each member that was sent.
    pub(crate) fn store(&mut self, game: &mut GameEntity) {
        if let Some(hints) = self.save_paths.take() {
            game.suggested_save_paths = hints;
        }
        if let Some(hints) = self.config_paths.take() {
            game.suggested_config_paths = hints;
        }
    }

    /// One warning when any hint was dropped.
    pub(crate) fn report(&self, inner: &Inner, game: Uuid) {
        if self.dropped == 0 {
            return;
        }
        let message = format!(
            "{} path hints from {} were dropped; see the refresh's skipped list",
            self.dropped, self.capability
        );
        let level = DiagnosticLevel::Warning;
        let found = entry(
            level,
            DiagnosticSource::Extension,
            DROPPED,
            message,
            Some(game),
        );
        inner.log.write(vec![found]);
    }
}

#[cfg(test)]
#[path = "refresh_hints_tests.rs"]
mod tests;
