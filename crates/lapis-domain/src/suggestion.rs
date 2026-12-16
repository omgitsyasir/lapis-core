//! Rule suggestions: a rule in the exact shape its setter takes, and why it was suggested.

use serde::{Deserialize, Serialize};

use crate::{AchievementSource, ConfigPathRule, SavePathRule};

/// One suggested rule. `rule` already passes the checks of the setter it belongs to, so a
/// host can apply it as is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleSuggestion<R> {
    pub rule: R,
    /// Why it was suggested, e.g. `found codex.ini in the install folder`.
    pub reason: String,
}

impl<R> RuleSuggestion<R> {
    pub fn new(rule: R, reason: impl Into<String>) -> Self {
        Self {
            rule,
            reason: reason.into(),
        }
    }
}

/// Every suggestion for one game, each list best first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RuleSuggestions {
    pub save_paths: Vec<RuleSuggestion<SavePathRule>>,
    pub achievement_sources: Vec<RuleSuggestion<AchievementSource>>,
    pub config_paths: Vec<RuleSuggestion<ConfigPathRule>>,
    /// Error codes of the providers that could not answer (e.g. `wiki.unavailable`).
    pub warnings: Vec<String>,
}

#[cfg(test)]
#[path = "suggestion_tests.rs"]
mod tests;
