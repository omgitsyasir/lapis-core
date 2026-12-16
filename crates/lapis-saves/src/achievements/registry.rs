//! The built-in parsers, in the order hosts list them.

use super::AchievementFileParser;
use super::gse::Gse;
use super::ini_formats::{ALI213, CODEX, ONLINE_FIX, RUNE};

static GSE: Gse = Gse;

static PARSERS: [&dyn AchievementFileParser; 5] = [&GSE, &CODEX, &RUNE, &ONLINE_FIX, &ALI213];

/// Every built-in parser: gse, codex, rune, onlineFix, ali213.
pub fn achievement_parsers() -> &'static [&'static dyn AchievementFileParser] {
    &PARSERS
}

/// The parser with this exact id.
pub fn achievement_parser(id: &str) -> Option<&'static dyn AchievementFileParser> {
    PARSERS.iter().copied().find(|parser| parser.id() == id)
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
