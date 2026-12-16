//! Which config path rules a game may hold.

use std::collections::HashSet;

use lapis_domain::{ConfigPathRule, pattern_folder_rule};

use crate::achievement_rules::MAX_RULES;
use crate::error::LibraryError;
use crate::refresh_wide::too_wide;
use crate::rule_pattern::{check_pattern, has_wildcard, segments};

const STORE_MESSAGE: &str = "store variables can't name config files";

/// Checks the count, then each rule in order: its pattern, where a snapshotted rule may
/// have wildcards, whether it takes in too much, and that no path comes twice.
pub(crate) fn check_config_paths(rules: &[ConfigPathRule]) -> Result<(), LibraryError> {
    if rules.len() > MAX_RULES {
        return Err(LibraryError::InvalidRulePattern {
            path: format!("{} rules", rules.len()),
            reason: "a game has at most 32 config paths",
        });
    }
    let mut seen = HashSet::new();
    for rule in rules {
        let invalid = |reason| LibraryError::InvalidRulePattern {
            path: rule.path.clone(),
            reason,
        };
        check_pattern(&rule.path, STORE_MESSAGE).map_err(invalid)?;
        if rule.snapshot && wild_folder(&rule.path) {
            return Err(invalid(
                "a snapshotted config path may have wildcards only in its file name",
            ));
        }
        let mut folder = pattern_folder_rule(&rule.path);
        // A file name that is all wildcard names every file, as the folder itself does.
        folder.include.retain(|p| !p.chars().all(|c| c == '*'));
        if too_wide(&folder) {
            return Err(LibraryError::RuleTooWide(rule.path.clone()));
        }
        if !seen.insert(rule.path.as_str()) {
            return Err(invalid("the same path is listed twice"));
        }
    }
    Ok(())
}

/// Whether a segment before the file name has a wildcard.
fn wild_folder(path: &str) -> bool {
    let segments = segments(path);
    let folders = segments.len().saturating_sub(1);
    segments[..folders].iter().any(|s| has_wildcard(s))
}

#[cfg(test)]
#[path = "config_rules_tests.rs"]
mod tests;
