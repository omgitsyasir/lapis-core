//! Which achievement source rules a game may hold.

use lapis_domain::{AchievementSource, pattern_folder_rule};

use crate::error::LibraryError;
use crate::refresh_wide::too_wide;
use crate::rule_pattern::check_pattern;

/// The most rules one game holds.
pub(crate) const MAX_RULES: usize = 32;
const STORE_MESSAGE: &str = "store variables can't name achievement files";

/// Checks each rule in order: its format, its pattern, then whether it takes in too much.
pub(crate) fn check_achievement_sources(rules: &[AchievementSource]) -> Result<(), LibraryError> {
    if rules.len() > MAX_RULES {
        return Err(LibraryError::InvalidRulePattern {
            path: format!("{} rules", rules.len()),
            reason: "a game has at most 32 achievement sources",
        });
    }
    for rule in rules {
        if lapis_saves::achievement_parser(&rule.format).is_none() {
            return Err(LibraryError::UnknownAchievementFormat(rule.format.clone()));
        }
        check_pattern(&rule.path, STORE_MESSAGE).map_err(|reason| {
            LibraryError::InvalidRulePattern {
                path: rule.path.clone(),
                reason,
            }
        })?;
        if too_wide(&pattern_folder_rule(&rule.path)) {
            return Err(LibraryError::RuleTooWide(rule.path.clone()));
        }
    }
    Ok(())
}

/// What the engine says a file unlock came from.
pub(crate) fn source_label(format: &str) -> String {
    format!("file:{format}")
}

#[cfg(test)]
#[path = "achievement_rules_tests.rs"]
mod tests;
