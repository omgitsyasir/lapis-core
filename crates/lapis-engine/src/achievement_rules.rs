//! Which achievement source rules a game may hold.

use lapis_domain::{AchievementSource, SavePathRule};

use crate::error::LibraryError;
use crate::refresh_wide::too_wide;

/// The most rules one game holds.
pub(crate) const MAX_RULES: usize = 32;
/// The longest pattern, in characters.
const MAX_PATTERN_CHARS: usize = 1024;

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
        check_pattern(&rule.path).map_err(|reason| LibraryError::InvalidRulePattern {
            path: rule.path.clone(),
            reason,
        })?;
        if too_wide(&as_save_rule(&rule.path)) {
            return Err(LibraryError::RuleTooWide(rule.path.clone()));
        }
    }
    Ok(())
}

/// What the engine says a file unlock came from.
pub(crate) fn source_label(format: &str) -> String {
    format!("file:{format}")
}

fn segments(path: &str) -> Vec<&str> {
    path.split(['/', '\\']).collect()
}

fn has_wildcard(segment: &str) -> bool {
    segment.contains(['*', '?'])
}

fn check_pattern(path: &str) -> Result<(), &'static str> {
    if path.trim().is_empty() {
        return Err("it is blank");
    }
    if path.chars().count() > MAX_PATTERN_CHARS {
        return Err("it is longer than 1024 characters");
    }
    if path.contains('\0') {
        return Err("it holds a NUL character");
    }
    if path.contains("{Store") {
        return Err("store variables can't name achievement files");
    }
    let segments = segments(path);
    let (first, rest) = segments.split_first().ok_or("it is blank")?;
    if has_wildcard(first) {
        return Err("its first segment has a wildcard");
    }
    if !is_anchor(first) {
        return Err("it doesn't start at {InstallDir}, a variable, ~, a drive or /");
    }
    if rest.last().is_none_or(|last| last.is_empty()) {
        return Err("it doesn't end in a file name");
    }
    for segment in rest {
        match *segment {
            "" => return Err("it has an empty segment"),
            "." | ".." => return Err("it has a '.' or '..' segment"),
            s if s.contains("**") => return Err("'**' is not supported"),
            _ => {}
        }
    }
    Ok(())
}

/// `{InstallDir}`, `%VAR%`, `~`, `$VAR`, `${VAR}`, a drive (`C:`) or the root (empty).
fn is_anchor(first: &str) -> bool {
    let bytes = first.as_bytes();
    let drive = bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let percent = first.len() > 2 && first.starts_with('%') && first.ends_with('%');
    let percent = percent && first.matches('%').count() == 2;
    let dollar = first.len() > 1 && first.starts_with('$');
    first.is_empty() || first == "~" || first == "{InstallDir}" || percent || dollar || drive
}

/// The folder the pattern reads, as a save rule: the fixed segments before the first
/// wildcard, with the file name as an include when the wildcard is only there.
fn as_save_rule(path: &str) -> SavePathRule {
    let segments = segments(path);
    let last = segments.len().saturating_sub(1);
    let first_wild = segments.iter().position(|s| has_wildcard(s));
    let (folder, include) = match first_wild {
        Some(index) if index < last => (&segments[..index], Vec::new()),
        _ => (&segments[..last], vec![segments[last].to_owned()]),
    };
    SavePathRule {
        path: folder.join("/"),
        include,
        ..Default::default()
    }
}

#[cfg(test)]
#[path = "achievement_rules_tests.rs"]
mod tests;
